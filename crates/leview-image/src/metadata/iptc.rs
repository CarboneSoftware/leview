//! Reads the records of IPTC, with which the press describes its photos.

use leview_core::facts::{Details, Group};

use super::in_words;

/// Those of the second record that people can read.
const NAMES: [(u8, &str); 33] = [
    (5, "ObjectName"),
    (7, "EditStatus"),
    (10, "Urgency"),
    (12, "Subject"),
    (15, "Category"),
    (20, "SupplementalCategory"),
    (22, "FixtureIdentifier"),
    (25, "Keywords"),
    (26, "LocationCode"),
    (27, "LocationName"),
    (30, "ReleaseDate"),
    (35, "ReleaseTime"),
    (37, "ExpirationDate"),
    (38, "ExpirationTime"),
    (40, "SpecialInstructions"),
    (55, "DateCreated"),
    (60, "TimeCreated"),
    (62, "DigitalCreationDate"),
    (63, "DigitalCreationTime"),
    (65, "OriginatingProgram"),
    (70, "ProgramVersion"),
    (80, "Byline"),
    (85, "BylineTitle"),
    (90, "City"),
    (92, "Sublocation"),
    (95, "ProvinceOrState"),
    (100, "CountryCode"),
    (101, "Country"),
    (105, "Headline"),
    (110, "Credit"),
    (115, "Source"),
    (116, "Copyright"),
    (120, "Caption"),
];
/// The one that says how the letters of the others are written.
const WRITING: (u8, u8) = (1, 90);

pub fn list(records: &[u8], all: &mut Details) {
    let mut is_utf_8 = false;
    // Those that come several times, such as each keyword, are together.
    let mut values: Vec<(&str, String)> = Vec::new();
    let mut rest = records;
    while let [0x1C, record, number, high, low, after @ ..] = rest {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // A longer one says the length of its length. None that people read has it.
        let Some((bytes, next)) = after.split_at_checked(length) else {
            break;
        };
        rest = next;
        if (*record, *number) == WRITING {
            is_utf_8 = bytes == b"\x1B%G";
        }
        let name = NAMES.iter().find(|(of, _)| of == number);
        let (2, Some((_, name))) = (*record, name) else {
            continue;
        };
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) if is_utf_8 => String::from_utf8_lossy(bytes).into_owned(),
            Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
        };
        match values.iter_mut().find(|(of, _)| of == name) {
            Some((_, value)) => {
                value.push_str(", ");
                value.push_str(&text);
            }
            None => values.push((name, text)),
        }
    }
    for (name, value) in values {
        all.add(Group::Iptc, &format!("IPTC {}", in_words(name)), &value);
    }
}
