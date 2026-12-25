//! The length that a cut AVI or WMV file had. FFmpeg gives the length of what is left of an AVI, and none for a
//! WMV, so for these two the end of what is left looks like the end of the file. Both say in their header how
//! many bytes they have.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// More than what comes before the fields that are looked for.
const HEAD: u64 = 64 * 1024;
/// A long AVI is a row of pieces, of 1 GiB or more.
const PIECES: usize = 1024;

const ASF_HEADER: [u8; 16] = [
    0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const ASF_FILE: [u8; 16] = [
    0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];

/// The milliseconds that the file says it lasts, only if it also says that it has more bytes than there are.
pub fn of_cut_file(path: &Path) -> io::Result<Option<u64>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut head = Vec::new();
    file.by_ref().take(HEAD).read_to_end(&mut head)?;
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI ") {
        return Ok(if is_cut_avi(&mut file, size)? {
            avi_length(&head)
        } else {
            None
        });
    }
    Ok(asf_length(&head, size))
}

fn is_cut_avi(file: &mut (impl Read + Seek), size: u64) -> io::Result<bool> {
    let mut at = 0;
    for _ in 0..PIECES {
        if at + 8 > size {
            break;
        }
        file.seek(SeekFrom::Start(at))?;
        let mut start = [0; 8];
        file.read_exact(&mut start)?;
        let Some(length) = start
            .starts_with(b"RIFF")
            .then(|| u32_at(&start, 4))
            .flatten()
        else {
            break;
        };
        at += 8 + u64::from(length);
        if at > size {
            return Ok(true);
        }
        // They start at even places.
        at += at % 2;
    }
    Ok(false)
}

/// From the header of its first track, which counts the pictures of all the pieces.
fn avi_length(head: &[u8]) -> Option<u64> {
    let mut at = 12;
    loop {
        let name = head.get(at..at + 4)?;
        let body = at + 8;
        if name == b"strh" {
            let [scale, rate, count] =
                [20, 24, 32].map(|field| u32_at(head, body + field).map(u64::from));
            return (count? * 1000).checked_mul(scale?)?.checked_div(rate?);
        }
        at = if name == b"LIST" {
            // Its first piece comes after its own name.
            body + 4
        } else {
            let length = usize::try_from(u32_at(head, at + 4)?).ok()?;
            body.checked_add(length)?.checked_next_multiple_of(2)?
        };
    }
}

fn asf_length(head: &[u8], size: u64) -> Option<u64> {
    if !head.starts_with(&ASF_HEADER) {
        return None;
    }
    let mut at = 30;
    loop {
        let object = head.get(at..)?;
        if !object.starts_with(&ASF_FILE) {
            let length = usize::try_from(u64_at(object, 16)?).ok()?;
            // Less than its own header would not go forward.
            at = at.checked_add(length.max(24))?;
            continue;
        }
        let is_live = u32_at(object, 88)? & 1 != 0;
        if is_live || u64_at(object, 40)? <= size {
            return None;
        }
        // In units of 100 ns, with the time that players wait before they start.
        return (u64_at(object, 64)? / 10_000).checked_sub(u64_at(object, 80)?);
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(field.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let field = bytes.get(at..at.checked_add(8)?)?;
    Some(u64::from_le_bytes(field.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// 250 pictures of 1/25 s.
    fn avi() -> Vec<u8> {
        let mut track = b"vids".to_vec();
        track.resize(20, 0);
        for field in [1_u32, 25, 0, 250] {
            track.extend(field.to_le_bytes());
        }
        let piece = |name: &[u8], body: &[u8]| {
            let length = u32::try_from(body.len()).unwrap().to_le_bytes();
            [name, &length, body].concat()
        };
        let list = [b"strl".as_slice(), &piece(b"strh", &track)].concat();
        let header = [piece(b"avih", &[0; 56]), piece(b"LIST", &list)].concat();
        let body = [
            b"AVI ".as_slice(),
            &piece(b"LIST", &[b"hdrl".as_slice(), &header].concat()),
            &piece(b"JUNK", &[0; 100]),
        ];
        piece(b"RIFF", &body.concat())
    }

    /// 10 s, and 3 s before they start.
    fn asf(size: u64, flags: u32) -> Vec<u8> {
        let mut bytes = ASF_HEADER.to_vec();
        bytes.resize(30, 0);
        // Another object before.
        bytes.extend([7; 16]);
        bytes.extend(40_u64.to_le_bytes());
        bytes.extend([0; 16]);
        bytes.extend(ASF_FILE);
        bytes.extend(104_u64.to_le_bytes());
        bytes.extend([0; 16]);
        for field in [size, 0, 0, 130_000_000, 0, 3_000] {
            bytes.extend(field.to_le_bytes());
        }
        bytes.extend(flags.to_le_bytes());
        bytes.extend([0; 12]);
        bytes
    }

    #[test]
    fn an_avi_is_cut_if_one_of_its_pieces_is() {
        let is_cut = |bytes: &[u8]| {
            let size = u64::try_from(bytes.len()).unwrap();
            is_cut_avi(&mut Cursor::new(bytes), size).unwrap()
        };
        let whole = avi();
        assert_eq!(avi_length(&whole), Some(10_000));
        assert!(!is_cut(&whole));
        assert!(is_cut(&whole[..whole.len() - 1]));
        let long = [whole.as_slice(), &whole].concat();
        assert!(!is_cut(&long));
        assert!(is_cut(&long[..long.len() - 1]));
        // What some programs leave after the end.
        assert!(!is_cut(&[whole.as_slice(), &[0; 50]].concat()));
        // A recording that was never closed does not say its size.
        let mut open = whole;
        open[4..8].fill(0);
        assert!(!is_cut(&open));
    }

    #[test]
    fn a_wmv_is_cut_if_it_has_less_than_it_says() {
        assert_eq!(asf_length(&asf(5_000, 2), 4_999), Some(10_000));
        assert_eq!(asf_length(&asf(5_000, 2), 5_000), None);
        // In a broadcast, neither the size nor the length means anything.
        assert_eq!(asf_length(&asf(5_000, 1), 4_999), None);
    }

    #[test]
    fn a_header_that_is_cut_or_wrong_says_nothing() {
        for whole in [avi(), asf(5_000, 2)] {
            for end in 0..whole.len() {
                let head = &whole[..end];
                if head.starts_with(b"RIFF") {
                    avi_length(head);
                }
                asf_length(head, 10);
            }
        }
        let mut endless = avi();
        endless[16..20].fill(0xFF);
        endless[28..32].fill(0xFF);
        assert_eq!(avi_length(&endless), None);
        let mut still = asf(5_000, 2);
        still[46..54].fill(0);
        assert_eq!(asf_length(&still, 10), None);
    }
}
