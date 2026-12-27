//! What the values of EXIF say of how the photo was taken. The library knows their names and what each one means.

use exif::{Context, Field, In, Rational, SRational, Tag, Value};
use leview_core::facts::{
    Capture, DateTime, Details, Group, Location, PhotoFields, VALUE_LETTERS, device, value,
};

use super::as_title;
use super::entries::{Entries, Order, Part};

/// Those of Windows, in UTF-16.
const WINDOWS: [(u16, &str); 5] = [
    (0x9C9B, "Windows title"),
    (0x9C9C, "Windows comment"),
    (0x9C9D, "Windows author"),
    (0x9C9E, "Windows keywords"),
    (0x9C9F, "Windows subject"),
];

/// The values of the first picture, with their meaning.
pub struct Tags {
    fields: Vec<Field>,
}

impl From<Entries> for Tags {
    fn from(entries: Entries) -> Self {
        let order = entries.order;
        let fields = entries.list.into_iter().filter_map(|entry| {
            let context = match entry.part {
                Part::Image => Context::Tiff,
                Part::Capture => Context::Exif,
                Part::Place => Context::Gps,
                Part::Interop => Context::Interop,
            };
            Some(Field {
                tag: Tag(context, entry.number),
                ifd_num: In::PRIMARY,
                value: meaning(entry.kind, entry.bytes, order)?,
            })
        });
        Self {
            fields: fields.collect(),
        }
    }
}

/// The value as the library has it. Nothing if it is not for people.
fn meaning(kind: u16, bytes: Vec<u8>, order: Order) -> Option<Value> {
    let numbers = |size: usize| bytes.chunks_exact(size).map(|bytes| order.number(bytes));
    let pairs = || {
        bytes.as_chunks::<8>().0.iter().map(|bytes| {
            let (above, below) = bytes.split_at(4);
            [order.number(above) as u32, order.number(below) as u32]
        })
    };
    Some(match kind {
        1 => Value::Byte(bytes),
        2 => Value::Ascii(
            bytes
                .split(|byte| *byte == 0)
                .filter(|text| !text.is_empty())
                .map(<[u8]>::to_vec)
                .collect(),
        ),
        3 => Value::Short(numbers(2).map(|number| number as u16).collect()),
        4 | 13 => Value::Long(numbers(4).map(|number| number as u32).collect()),
        5 => Value::Rational(
            pairs()
                .map(|[num, denom]| Rational { num, denom })
                .collect(),
        ),
        6 => Value::SByte(bytes.iter().map(|byte| *byte as i8).collect()),
        7 => Value::Undefined(bytes, 0),
        8 => Value::SShort(numbers(2).map(|number| number as i16).collect()),
        9 => Value::SLong(numbers(4).map(|number| number as i32).collect()),
        10 => Value::SRational(
            pairs()
                .map(|[num, denom]| SRational {
                    num: num as i32,
                    denom: denom as i32,
                })
                .collect(),
        ),
        11 => Value::Float(
            numbers(4)
                .map(|number| f32::from_bits(number as u32))
                .collect(),
        ),
        12 => Value::Double(numbers(8).map(f64::from_bits).collect()),
        // Those of 8 bytes are places of the file.
        _ => return None,
    })
}

impl Tags {
    fn field(&self, tag: Tag) -> Option<&Field> {
        self.fields.iter().find(|field| field.tag == tag)
    }

    fn text(&self, tag: Tag) -> Option<String> {
        match &self.field(tag)?.value {
            Value::Ascii(texts) => value(&String::from_utf8_lossy(texts.first()?)),
            _ => None,
        }
    }

    fn numbers(&self, tag: Tag) -> Vec<f64> {
        match self.field(tag).map(|field| &field.value) {
            Some(Value::Rational(numbers)) => numbers.iter().map(Rational::to_f64).collect(),
            Some(Value::SRational(numbers)) => numbers.iter().map(SRational::to_f64).collect(),
            Some(Value::Short(numbers)) => numbers.iter().map(|&number| number.into()).collect(),
            Some(Value::Long(numbers)) => numbers.iter().map(|&number| number.into()).collect(),
            _ => Vec::new(),
        }
    }

    /// One that is not zero, with which the cameras say that they do not know it.
    fn measure(&self, tag: Tag) -> Option<f64> {
        let number = *self.numbers(tag).first()?;
        (number.is_finite() && number > 0.0).then_some(number)
    }

    fn coordinate(&self, tag: Tag, side: Tag, [positive, negative]: [&str; 2]) -> Option<f64> {
        let numbers = self.numbers(tag);
        let [degrees, rest @ ..] = &numbers[..] else {
            return None;
        };
        // One without minutes or seconds can leave them out, or say nothing divided by nothing.
        let part = |at: usize| match rest.get(at) {
            Some(number) if number.is_nan() => 0.0,
            Some(number) => *number,
            None => 0.0,
        };
        let value = degrees + part(0) / 60.0 + part(1) / 3600.0;
        let side = self.text(side)?.to_uppercase();
        if side.starts_with(positive) {
            Some(value)
        } else {
            side.starts_with(negative).then_some(-value)
        }
    }

    fn location(&self) -> Option<Location> {
        Location::new(
            self.coordinate(Tag::GPSLatitude, Tag::GPSLatitudeRef, ["N", "S"])?,
            self.coordinate(Tag::GPSLongitude, Tag::GPSLongitudeRef, ["E", "W"])?,
        )
    }
}

/// The values that have a place in the panel, and the list with the other ones.
pub fn sorted_out(tags: Tags) -> (PhotoFields, Details) {
    // The position is in its place, or it is not a position.
    let mut shown = vec![
        Tag::GPSLatitude,
        Tag::GPSLatitudeRef,
        Tag::GPSLongitude,
        Tag::GPSLongitudeRef,
    ];
    let taken = [Tag::DateTimeOriginal, Tag::DateTimeDigitized]
        .into_iter()
        .find_map(|tag| {
            let at = DateTime::read(&tags.text(tag)?)?;
            shown.push(tag);
            Some(at)
        });
    let make = tags.text(Tag::Make);
    let model = tags.text(Tag::Model);
    shown.extend([Tag::Make, Tag::Model]);
    let lens = tags.text(Tag::LensModel);
    shown.extend(lens.is_some().then_some(Tag::LensModel));
    let mut measure = |tag| {
        let number = tags.measure(tag);
        shown.extend(number.is_some().then_some(tag));
        number
    };
    let aperture = measure(Tag::FNumber);
    let exposure = measure(Tag::ExposureTime);
    let focal_length = measure(Tag::FocalLength);
    // The first one has only 16 bits, so a camera that goes further fills it and uses another one.
    let iso = [
        Tag::PhotographicSensitivity,
        Tag::RecommendedExposureIndex,
        Tag::ISOSpeed,
        Tag::StandardOutputSensitivity,
    ]
    .into_iter()
    .find_map(|tag| {
        let number = tags.measure(tag).filter(|number| *number != 65_535.0)?;
        shown.push(tag);
        Some(number as u32)
    });
    let fields = PhotoFields {
        capture: Capture {
            taken,
            camera: device(make, model),
            lens,
            aperture,
            exposure,
            iso,
            focal_length,
        },
        location: tags.location(),
    };

    let mut all = Details::default();
    for field in &tags.fields {
        if shown.contains(&field.tag) {
            continue;
        }
        if let Some((name, text)) = described(&tags, field)
            && !all.add(Group::Exif, &name, &text)
        {
            break;
        }
    }
    (fields, all)
}

/// The name and the value of a field, if people can read them.
fn described(tags: &Tags, field: &Field) -> Option<(String, String)> {
    let Field { tag, value, .. } = field;
    if tag.context() == Context::Tiff
        && let Some((_, name)) = WINDOWS.iter().find(|(number, _)| *number == tag.number())
    {
        let Value::Byte(bytes) = value else {
            return None;
        };
        return Some(((*name).to_owned(), utf_16(bytes, u16::from_le_bytes)));
    }
    // Where the pixels are in the file, and what only the camera understands.
    let is_for_programs = [
        Tag::StripOffsets,
        Tag::StripByteCounts,
        Tag::TileOffsets,
        Tag::TileByteCounts,
        Tag::JPEGInterchangeFormat,
        Tag::JPEGInterchangeFormatLength,
        Tag::MakerNote,
        Tag::TransferFunction,
    ];
    // It is written in the value that follows it.
    let is_reference = tag.context() == Context::Gps
        && tag.to_string().ends_with("Ref")
        && tags.field(Tag(Context::Gps, tag.number() + 1)).is_some();
    if tag.description().is_none() || is_for_programs.contains(tag) || is_reference {
        return None;
    }
    let text = match value {
        Value::Ascii(texts) => texts
            .iter()
            .map(|text| String::from_utf8_lossy(text))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Undefined(bytes, _)
            if [
                Tag::UserComment,
                Tag::GPSProcessingMethod,
                Tag::GPSAreaInformation,
            ]
            .contains(tag) =>
        {
            comment(bytes)?
        }
        value if count(value) * 2 > VALUE_LETTERS => return None,
        _ => {
            let shown = field.display_value();
            let text = match unit(tags, *tag) {
                Unit::Itself => shown.with_unit(()).to_string(),
                Unit::Field(unit) => shown.with_unit(unit).to_string(),
                Unit::Missing => shown.to_string(),
            };
            match value {
                // Bytes without a meaning.
                Value::Undefined(..) if text.starts_with("0x") => return None,
                Value::Rational(_) | Value::SRational(_) => short_decimals(&text),
                _ => text,
            }
        }
    };
    Some((as_title(&tag.to_string()), text))
}

/// Without the endless decimals of a third.
fn short_decimals(text: &str) -> String {
    const DECIMALS: usize = 4;
    let mut decimals = None;
    let is_kept = |letter: &char| {
        decimals = match (letter, decimals) {
            ('.', _) => Some(0),
            (letter, Some(count)) if letter.is_ascii_digit() => Some(count + 1),
            _ => None,
        };
        decimals.is_none_or(|count| count <= DECIMALS)
    };
    text.chars().filter(is_kept).collect()
}

fn count(value: &Value) -> usize {
    match value {
        Value::Byte(list) | Value::Undefined(list, _) => list.len(),
        Value::Ascii(list) => list.len(),
        Value::Short(list) => list.len(),
        Value::Long(list) => list.len(),
        Value::Rational(list) => list.len(),
        Value::SByte(list) => list.len(),
        Value::SShort(list) => list.len(),
        Value::SLong(list) => list.len(),
        Value::SRational(list) => list.len(),
        Value::Float(list) => list.len(),
        Value::Double(list) => list.len(),
        Value::Unknown(..) => 0,
    }
}

/// What says in which unit a value is.
enum Unit<'a> {
    /// Always the same one, or the one that the standard gives.
    Itself,
    Field(&'a Field),
    Missing,
}

fn unit(tags: &Tags, tag: Tag) -> Unit<'_> {
    let other = match tag {
        Tag::XResolution | Tag::YResolution => Tag::ResolutionUnit,
        Tag::FocalPlaneXResolution | Tag::FocalPlaneYResolution => Tag::FocalPlaneResolutionUnit,
        // In them the one before each value.
        Tag::GPSAltitude
        | Tag::GPSSpeed
        | Tag::GPSTrack
        | Tag::GPSImgDirection
        | Tag::GPSDestLatitude
        | Tag::GPSDestLongitude
        | Tag::GPSDestBearing
        | Tag::GPSDestDistance => Tag(Context::Gps, tag.number() - 1),
        _ => return Unit::Itself,
    };
    match tags.field(other) {
        Some(field) => Unit::Field(field),
        None if other.default_value().is_some() => Unit::Itself,
        None => Unit::Missing,
    }
}

/// A text whose first 8 bytes say how it is written.
fn comment(bytes: &[u8]) -> Option<String> {
    let (writing, text) = bytes.split_at_checked(8)?;
    Some(match writing {
        // Each program writes its bytes in its own order, so the one that gives more plain letters is right.
        b"UNICODE\0" => {
            let little = utf_16(text, u16::from_le_bytes);
            let big = utf_16(text, u16::from_be_bytes);
            let plain = |text: &str| text.chars().filter(|letter| *letter < '\u{250}').count();
            if plain(&big) > plain(&little) {
                big
            } else {
                little
            }
        }
        b"JIS\0\0\0\0\0" => return None,
        _ => String::from_utf8_lossy(text)
            .trim_end_matches('\0')
            .to_owned(),
    })
}

fn utf_16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|unit| read(*unit));
    char::decode_utf16(units.take_while(|unit| *unit != 0))
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
