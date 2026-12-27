//! Finds the metadata in each format of file.

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use flate2::read::ZlibDecoder;
use leview_core::Error;

use super::entries::{self, Entries};
use super::{BLOCK_BYTES, Found};

/// Parts of a file that are looked at. Even a large PNG has fewer.
const PARTS: usize = 200_000;
/// Bytes of a text of a PNG or a GIF.
const TEXT_BYTES: u64 = 64 << 10;

/// What the file has, and its EXIF already read. A file that ends too soon gives what comes before its end.
pub fn read(file: &mut (impl Read + Seek)) -> Result<(Found, Option<Entries>), Error> {
    let mut head = [0; 12];
    let length = file.by_ref().take(12).read(&mut head)?;
    file.rewind()?;
    let mut found = Found::default();
    let read = match &head[..length] {
        [0xFF, 0xD8, ..] => jpeg(file, &mut found),
        [0x89, b'P', b'N', b'G', ..] => png(file, &mut found),
        [b'G', b'I', b'F', b'8', ..] => gif(file, &mut found),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp(file, &mut found),
        [b'I', b'I', ..] | [b'M', b'M', ..] => {
            // A TIFF is its own EXIF, and has the other two as values of it.
            let mut entries = entries::read(file);
            if let Some(entries) = &mut entries {
                found.xmp = entries.xmp.take();
                found.iptc = entries.iptc.take();
            }
            return Ok((found, entries));
        }
        _ => Ok(()),
    };
    if let Err(error) = read
        && error.kind() != io::ErrorKind::UnexpectedEof
    {
        return Err(error.into());
    }
    let entries = found.exif.take().and_then(|block| {
        let block = block.strip_prefix(b"Exif\0\0").unwrap_or(&block);
        entries::read(&mut Cursor::new(block))
    });
    Ok((found, entries))
}

fn array<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Reads all of a part, or skips it if it is too long.
fn part(file: &mut (impl Read + Seek), length: u64, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if length > limit {
        skip(file, length)?;
    } else if file.take(length).read_to_end(&mut bytes)? as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(bytes)
}

fn skip(file: &mut impl Seek, length: u64) -> io::Result<()> {
    let by = i64::try_from(length).map_err(|_| io::Error::from(io::ErrorKind::UnexpectedEof))?;
    file.seek(SeekFrom::Current(by)).map(|_| ())
}

fn jpeg(file: &mut (impl Read + Seek), found: &mut Found) -> io::Result<()> {
    const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";
    let mut resources = Vec::new();
    skip(file, 2)?;
    for _ in 0..PARTS {
        let [mark, mut kind] = array(file)?;
        if mark != 0xFF {
            break;
        }
        while kind == 0xFF {
            [kind] = array(file)?;
        }
        // The picture starts, or everything ends.
        if matches!(kind, 0xDA | 0xD9) {
            break;
        }
        if matches!(kind, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        let length = u64::from(u16::from_be_bytes(array(file)?)).saturating_sub(2);
        match kind {
            0xE1 => {
                let block = part(file, length, BLOCK_BYTES)?;
                if block.starts_with(b"Exif\0\0") {
                    // The last one, as its decoder does with the turn of the picture.
                    found.exif = Some(block);
                } else if let Some(packet) = block.strip_prefix(XMP) {
                    found.xmp.get_or_insert_with(|| packet.to_vec());
                }
            }
            // Long resources go on in the next segment.
            0xED => {
                let block = part(file, length, BLOCK_BYTES)?;
                if let Some(block) = block.strip_prefix(PHOTOSHOP)
                    && resources.len() as u64 <= BLOCK_BYTES
                {
                    resources.extend(block);
                }
            }
            0xFE => {
                let block = part(file, length, BLOCK_BYTES)?;
                text(found, "Comment", &block);
            }
            _ => skip(file, length)?,
        }
    }
    found.iptc = in_resources(&resources).map(<[u8]>::to_vec);
    Ok(())
}

/// The records of IPTC among the resources of Photoshop.
fn in_resources(mut rest: &[u8]) -> Option<&[u8]> {
    const RECORDS: u16 = 0x0404;
    loop {
        rest = rest.strip_prefix(b"8BIM")?;
        let kind = u16::from_be_bytes(*rest.first_chunk()?);
        // A name with its length, which take an even number of bytes, as the content does.
        let name = 1 + usize::from(*rest.get(2)?);
        rest = rest.get(2 + name + name % 2..)?;
        let length = u32::from_be_bytes(*rest.first_chunk()?) as usize;
        rest = rest.get(4..)?;
        if kind == RECORDS {
            return Some(rest.get(..length).unwrap_or(rest));
        }
        rest = rest.get(length.checked_add(length % 2)?..)?;
    }
}

fn png(file: &mut (impl Read + Seek), found: &mut Found) -> io::Result<()> {
    skip(file, 8)?;
    for _ in 0..PARTS {
        let length = u64::from(u32::from_be_bytes(array(file)?));
        let kind: [u8; 4] = array(file)?;
        match &kind {
            b"eXIf" => {
                found.is_partial |= length > BLOCK_BYTES;
                found.exif = Some(part(file, length, BLOCK_BYTES)?);
            }
            b"tEXt" | b"zTXt" | b"iTXt" => {
                found.is_partial |= length > BLOCK_BYTES;
                let block = part(file, length, BLOCK_BYTES)?;
                png_text(&kind, &block, found);
            }
            b"IEND" => break,
            _ => skip(file, length)?,
        }
        // Its checksum.
        skip(file, 4)?;
    }
    Ok(())
}

fn png_text(kind: &[u8; 4], block: &[u8], found: &mut Found) -> Option<()> {
    let (name, rest) = split_at_zero(block)?;
    let name = latin(name);
    let is_xmp = name == "XML:com.adobe.xmp";
    let limit = if is_xmp { BLOCK_BYTES } else { TEXT_BYTES };
    let inflated = |bytes: &[u8]| {
        let mut text = Vec::new();
        // What comes before an error is still good.
        ZlibDecoder::new(bytes)
            .take(limit)
            .read_to_end(&mut text)
            .ok();
        text
    };
    // It ends where the limit is, so there may be more.
    let mut is_cut = false;
    let mut look = |length: usize| is_cut |= length as u64 >= limit;
    let value = match kind {
        b"tEXt" => {
            look(rest.len());
            latin(rest)
        }
        b"zTXt" => {
            let bytes = inflated(rest.get(1..)?);
            look(bytes.len());
            latin(&bytes)
        }
        _ => {
            let [is_compressed, _, rest @ ..] = rest else {
                return None;
            };
            let (_language, rest) = split_at_zero(rest)?;
            let (_translated, bytes) = split_at_zero(rest)?;
            let bytes = if *is_compressed == 1 {
                inflated(bytes)
            } else {
                bytes[..bytes.len().min(limit as usize)].to_vec()
            };
            look(bytes.len());
            if is_xmp {
                found.is_partial |= is_cut;
                found.xmp.get_or_insert(bytes);
                return Some(());
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };
    // Those are blocks of bytes, written as numbers.
    if name.starts_with("Raw profile type") {
        found.is_partial = true;
    } else {
        found.is_partial |= is_cut;
        found.add_text(name, value);
    }
    Some(())
}

fn split_at_zero(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|byte| *byte == 0)?;
    Some((&bytes[..end], &bytes[end + 1..]))
}

fn latin(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(TEXT_BYTES as usize)
        .map(|byte| char::from(*byte))
        .collect()
}

fn webp(file: &mut (impl Read + Seek), found: &mut Found) -> io::Result<()> {
    skip(file, 12)?;
    for _ in 0..PARTS {
        let kind: [u8; 4] = array(file)?;
        let length = u64::from(u32::from_le_bytes(array(file)?));
        match &kind {
            b"EXIF" | b"XMP " => {
                found.is_partial |= length > BLOCK_BYTES;
                let block = Some(part(file, length, BLOCK_BYTES)?);
                if &kind == b"EXIF" {
                    found.exif = block;
                } else {
                    found.xmp = block;
                }
            }
            _ => skip(file, length)?,
        }
        skip(file, length % 2)?;
    }
    Ok(())
}

fn gif(file: &mut (impl Read + Seek), found: &mut Found) -> io::Result<()> {
    /// Bytes of a table of colours, by the byte that says whether there is one.
    fn table(flags: u8) -> u64 {
        if flags & 0x80 == 0 {
            0
        } else {
            3 << ((flags & 7) + 1)
        }
    }
    skip(file, 10)?;
    let [flags, _, _] = array(file)?;
    skip(file, table(flags))?;
    for _ in 0..PARTS {
        match array(file)? {
            [0x2C] => {
                skip(file, 8)?;
                let [flags] = array(file)?;
                // The size of its codes comes before its pixels.
                skip(file, table(flags) + 1)?;
                blocks(file, 0)?;
            }
            [0x21] => match array(file)? {
                [0xFE] => {
                    let comment = blocks(file, TEXT_BYTES as usize)?;
                    text(found, "Comment", &comment);
                }
                [0xFF] => {
                    let [length] = array(file)?;
                    let name = part(file, length.into(), 255)?;
                    if name == b"XMP DataXMP" {
                        found.xmp = Some(gif_xmp(file)?);
                    } else {
                        blocks(file, 0)?;
                    }
                }
                _ => {
                    blocks(file, 0)?;
                }
            },
            _ => break,
        }
    }
    Ok(())
}

/// Blocks with their length before each one, until an empty one. It keeps the first bytes.
fn blocks(file: &mut (impl Read + Seek), limit: usize) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    loop {
        let [length] = array(file)?;
        if length == 0 {
            return Ok(all);
        }
        if all.len() < limit {
            all.extend(part(file, length.into(), 255)?);
        } else {
            skip(file, length.into())?;
        }
    }
}

/// It is not in blocks: a tail of 258 bytes makes it look so for the others. Each length is a letter of it.
fn gif_xmp(file: &mut (impl Read + Seek)) -> io::Result<Vec<u8>> {
    let mut packet = Vec::new();
    loop {
        let [length] = array(file)?;
        if length == 0 {
            break;
        }
        let block = part(file, length.into(), 255)?;
        if (packet.len() as u64) < BLOCK_BYTES {
            packet.push(length);
            packet.extend(block);
        }
    }
    let tail = packet
        .array_windows()
        .position(|bytes| *bytes == [1, 0xFF, 0xFE, 0xFD]);
    packet.truncate(tail.unwrap_or(packet.len()));
    Ok(packet)
}

/// The writer of these does not say how its letters are written.
fn text(found: &mut Found, name: &str, bytes: &[u8]) {
    let value = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => latin(bytes),
    };
    found.add_text(name.to_owned(), value);
}
