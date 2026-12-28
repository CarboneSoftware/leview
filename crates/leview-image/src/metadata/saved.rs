//! The metadata of an image as it goes to a file that is saved from it (BR-04): the picture there is upright, has its own
//! size and its colours are those of sRGB. No small copy of the original picture goes with it, because it could show what
//! the user has cut or hidden.

use std::io::Cursor;
use std::ops::{Range, RangeInclusive};

use leview_core::formats::FormatId;
use leview_core::ipc::ExportMetadata;
use leview_core::picture::Size;
use memchr::memmem;
use roxmltree::{Attribute, Document, Node, ParsingOptions};

use super::attached::boxes;
use super::containers;
use super::density;
use super::entries::{
    self, CAPTURE, Entries, Entry, INTEROP, IPTC, Order, PLACE, Part, XMP, size_of,
};
use super::xmp::{NODES, RDF};
use crate::decode::heif;

/// What goes to a saved file of the values of the picture: the rest is about how its pixels were in the original.
const OF_IMAGE: [u16; 19] = [
    0x010D, // DocumentName
    0x010E, // ImageDescription
    0x010F, // Make
    0x0110, // Model
    0x011A, // XResolution
    0x011B, // YResolution
    0x0128, // ResolutionUnit
    0x0131, // Software
    0x0132, // DateTime
    0x013B, // Artist
    0x013C, // HostComputer
    0x4746, // Rating
    0x4749, // RatingPercent
    0x8298, // Copyright
    0x9C9B, // XPTitle
    0x9C9C, // XPComment
    0x9C9D, // XPAuthor
    0x9C9E, // XPKeywords
    0x9C9F, // XPSubject
];
/// Those that say how the pixels are in the original, or that are said or written in another way: the other parts, the
/// blocks, the colours, the layers and the other pictures. Nobody misses them.
fn is_of_pixels(number: u16) -> bool {
    matches!(
        number,
        // Its kind, its size, its compression and its strips.
        254..=259 | 262..=266 | 273 | 274 | 277..=281 | 284 | 288..=293 | 297 | 301
        // Its colours, its tiles and its extra channels.
        | 317..=325 | 330 | 332..=334 | 336 | 338..=347 | 512..=521 | 529..=532
        // The blocks and the other parts. Photoshop repeats some of them in its own.
        | 700 | 33_723 | 34_377 | 34_665 | 34_675 | 34_853 | 37_724
        // For a printer, and the empty space that Windows leaves.
        | 50_341 | 59_932 | 59_933
    )
}
const ORIENTATION: u16 = 0x0112;
const MAKER_NOTE: u16 = 0x927C;
const COMMENT: u16 = 0x9286;
const COLOUR_SPACE: u16 = 0xA001;
const WIDTH: u16 = 0xA002;
const HEIGHT: u16 = 0xA003;
/// Points of the original picture.
const PLACES_IN_PICTURE: [u16; 2] = [0x9214, 0xA214];
/// Which rules the colours follow. Those of sRGB are `R98`.
const INTEROP_INDEX: u16 = 0x0001;

const SHORT: u16 = 3;
const LONG: u16 = 4;

const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const SMALL_PICTURES: &str = "http://ns.adobe.com/xap/1.0/g/img/";
const NOTE: &str = "http://ns.adobe.com/xmp/note/";
/// About other things that the original file has after its picture, or in another block: a video, the depth, more light.
const OF_THE_FILE: [&str; 6] = [
    "http://ns.google.com/photos/1.0/container/",
    "http://ns.google.com/photos/1.0/camera/",
    "http://ns.google.com/photos/1.0/depthmap/",
    "http://ns.google.com/photos/1.0/image/",
    "http://ns.adobe.com/hdr-gain-map/1.0/",
    NOTE,
];

/// The metadata of an open image.
#[derive(Default)]
pub struct Original {
    entries: Option<Entries>,
    xmp: Option<Vec<u8>>,
    iptc: Option<Vec<u8>>,
    texts: Vec<(String, String)>,
    /// It has more, which could not be read whole.
    is_partial: bool,
}

impl Original {
    /// Reads that of a file that could be opened. What cannot be read is as if it were not there.
    pub fn read(bytes: &[u8], format: FormatId) -> Self {
        match format {
            FormatId::Heic | FormatId::Avif => {
                let blocks = heif::metadata(bytes).unwrap_or_default();
                Self {
                    entries: blocks.exif.and_then(|block| after_offset(&block)),
                    xmp: blocks.xmp,
                    is_partial: blocks.is_partial,
                    ..Self::default()
                }
            }
            FormatId::Jxl => Self::of_boxes(bytes),
            FormatId::Raw => Self::of_camera(bytes),
            FormatId::Tiff => {
                let whole = Self::of_container(bytes);
                let is_missed = whole.entries.as_ref().is_some_and(has_others);
                Self {
                    is_partial: whole.is_partial || is_missed,
                    ..whole
                }
            }
            _ => Self::of_container(bytes),
        }
    }

    fn of_container(bytes: &[u8]) -> Self {
        let Ok((found, entries)) = containers::read(&mut Cursor::new(bytes)) else {
            return Self::default();
        };
        Self {
            entries,
            xmp: found.xmp,
            iptc: found.iptc,
            texts: found.texts,
            is_partial: found.is_partial,
        }
    }

    /// JPEG XL. A picture that is not in boxes has no metadata.
    fn of_boxes(bytes: &[u8]) -> Self {
        let mut this = Self::default();
        for (name, content) in boxes(bytes) {
            match name {
                b"Exif" => this.entries = after_offset(content),
                b"xml " => this.xmp = Some(content.to_vec()),
                _ => {}
            }
        }
        this
    }

    /// Most files of a camera have the shape of a TIFF. The others say it in the photo that they have inside.
    fn of_camera(bytes: &[u8]) -> Self {
        let whole = Self::of_container(bytes);
        let has_values = |this: &Self| {
            let entries = this.entries.as_ref();
            entries.is_some_and(|entries| entries.list.iter().any(is_kept))
        };
        if has_values(&whole) {
            return whole;
        }
        let of_canon = Self {
            entries: canon(bytes),
            ..Self::default()
        };
        if has_values(&of_canon) {
            return of_canon;
        }
        memmem::find_iter(bytes, b"\xFF\xD8\xFF\xE1")
            // A file has few of them, so what comes after these is not one.
            .take(8)
            .map(|place| Self::of_container(&bytes[place..]))
            .find(has_values)
            .unwrap_or(whole)
    }

    /// The dots per inch of the upright picture, in hundredths.
    pub fn density(&self, bytes: &[u8], format: FormatId) -> Option<[u32; 2]> {
        density::of(bytes, format, self.entries.as_ref())
    }

    /// Makes it ready for a picture of this size. A block that is too long is left out, and that is said. If the picture
    /// `hides` something, so is all that could have a copy of it that nobody has recognised.
    pub fn for_size(&self, size: Size, hides: bool) -> ExportMetadata {
        let mut length = 0;
        let texts: Vec<_> = self
            .texts
            .iter()
            .filter(|(_, text)| !(hides && is_code(text)))
            .filter(|text| {
                let bytes = serde_json::to_vec(text).map_or(usize::MAX, |text| text.len() + 1);
                let fits = bytes <= ExportMetadata::TEXTS_BYTES - length - 2;
                length += if fits { bytes } else { 0 };
                fits
            })
            .cloned()
            .collect();
        let entries = self.entries.as_ref();
        let (exif, is_exif_partial) = entries
            .and_then(|entries| exif(entries, size, hides))
            .unwrap_or_default();
        let is_long = |entries: &Entries| {
            entries.left_out.iter().any(|(part, number)| {
                let is_block = *part == Part::Image && matches!(*number, XMP | IPTC);
                is_block || is_kept_number(*part, *number)
            })
        };
        let (xmp, is_xmp_partial) = match self.xmp.as_deref().filter(|packet| has_text(packet)) {
            Some(packet) => match xmp(packet, size, hides) {
                Some((packet, is_partial)) if packet.len() <= ExportMetadata::XMP_BYTES => {
                    (packet, is_partial)
                }
                _ => (Vec::new(), true),
            },
            None => (Vec::new(), false),
        };
        let iptc = self.iptc.as_deref().map(|records| iptc(records, hides));
        let (mut iptc, mut is_iptc_partial) = iptc.unwrap_or_default();
        if iptc.len() > ExportMetadata::IPTC_BYTES {
            is_iptc_partial = true;
            iptc.clear();
        }
        ExportMetadata {
            is_partial: self.is_partial
                || is_exif_partial
                || entries.is_some_and(is_long)
                || is_xmp_partial
                || is_iptc_partial
                || texts.len() < self.texts.len(),
            exif,
            xmp,
            iptc,
            texts,
        }
    }
}

/// Whether a TIFF says something of its picture that does not go to another file, such as where it is on a map.
fn has_others(entries: &Entries) -> bool {
    let written = entries.list.iter().map(|entry| (entry.part, entry.number));
    let mut all = written.chain(entries.left_out.iter().copied());
    all.any(|(part, number)| {
        part == Part::Image && !OF_IMAGE.contains(&number) && !is_of_pixels(number)
    })
}

/// Some files have a packet with only spaces.
fn has_text(packet: &[u8]) -> bool {
    packet
        .iter()
        .any(|byte| !byte.is_ascii_whitespace() && *byte != 0)
}

/// HEIC and JPEG XL say in four bytes how far the values are.
fn after_offset(block: &[u8]) -> Option<Entries> {
    let (offset, rest) = block.split_first_chunk::<4>()?;
    let block = rest.get(u32::from_be_bytes(*offset) as usize..)?;
    entries::read(&mut Cursor::new(
        block.strip_prefix(b"Exif\0\0").unwrap_or(block),
    ))
}

/// The CR3 of Canon has each part in a TIFF of its own.
fn canon(bytes: &[u8]) -> Option<Entries> {
    /// They are in the first part of the file.
    const NEAR: usize = 256 << 10;
    const PARTS: [(&[u8], Part); 3] = [
        (b"CMT1", Part::Image),
        (b"CMT2", Part::Capture),
        (b"CMT4", Part::Place),
    ];
    if bytes.get(4..12) != Some(b"ftypcrx ") {
        return None;
    }
    let head = &bytes[..bytes.len().min(NEAR)];
    let mut all: Option<Entries> = None;
    for (mark, part) in PARTS {
        let read = memmem::find(head, mark)
            .and_then(|place| entries::read(&mut Cursor::new(&head[place + mark.len()..])));
        let Some(mut read) = read else { continue };
        for entry in &mut read.list {
            // Its place was in the other one.
            (entry.part, entry.place) = (part, None);
        }
        match &mut all {
            Some(all) if all.order == read.order => all.list.extend(read.list),
            Some(_) => {}
            None => all = Some(read),
        }
    }
    all
}

fn is_kept(entry: &Entry) -> bool {
    // Those of 8 bytes and the places of other parts mean nothing in another file.
    let is_place = matches!(entry.kind, 13 | 16..=18);
    is_kept_number(entry.part, entry.number) && !is_place
}

fn is_kept_number(part: Part, number: u16) -> bool {
    match part {
        Part::Image => OF_IMAGE.contains(&number),
        Part::Capture => !PLACES_IN_PICTURE.contains(&number),
        Part::Place | Part::Interop => true,
    }
}

/// Nothing if the original has no values that go to another file. It also says whether some do not fit.
fn exif(original: &Entries, [width, height]: Size, hides: bool) -> Option<(Vec<u8>, bool)> {
    let order = original.order;
    let mut list: Vec<Entry> = original
        .list
        .iter()
        .filter(|entry| is_kept(entry))
        .cloned()
        .collect();
    if list.is_empty() {
        return None;
    }
    let is_other = list.iter().any(|entry| {
        (entry.part, entry.number) == (Part::Interop, INTEROP_INDEX)
            && !entry.bytes.starts_with(b"R98")
    });
    list.retain(|entry| !(is_other && entry.part == Part::Interop));
    for entry in &mut list {
        hide_pictures(&mut entry.bytes);
    }
    let count = list.len();
    list.retain(|entry| !(hides && may_have_picture(entry)));
    let mut is_partial = list.len() < count;
    let mut set = |part, number, kind, bytes| {
        list.retain(|entry| (entry.part, entry.number) != (part, number));
        list.push(Entry {
            part,
            number,
            kind,
            bytes,
            place: None,
        });
    };
    set(Part::Image, ORIENTATION, SHORT, order.short(1).to_vec());
    set(Part::Capture, COLOUR_SPACE, SHORT, order.short(1).to_vec());
    set(Part::Capture, WIDTH, LONG, order.long(width).to_vec());
    set(Part::Capture, HEIGHT, LONG, order.long(height).to_vec());
    loop {
        // What the camera notes often says how far things are from the beginning of the block, so it stays where it was.
        let still = list
            .iter()
            .find(|entry| (entry.part, entry.number) == (Part::Capture, MAKER_NOTE))
            .and_then(|entry| {
                let place = usize::try_from(entry.place?).ok()?;
                let end = place.checked_add(entry.bytes.len())?;
                (place >= HEAD && end <= ExportMetadata::EXIF_BYTES).then_some(place)
            });
        let (start, content) = lay_out(order, list.clone(), HEAD, still);
        let mut block = match order {
            Order::Little => b"II".to_vec(),
            Order::Big => b"MM".to_vec(),
        };
        block.extend(order.short(42));
        block.extend(order.long(start as u32));
        block.extend(content);
        if block.len() <= ExportMetadata::EXIF_BYTES {
            return Some((block, is_partial));
        }
        is_partial = true;
        // The longest one is not for people.
        let longest = (0..list.len()).max_by_key(|at| list[*at].bytes.len())?;
        list.remove(longest);
    }
}

/// Bytes before the first group of values of a TIFF.
const HEAD: usize = 8;

/// Writes values as a TIFF has them, from the byte `start` of the file on. Returns where the first group is and what goes
/// in the file. `still` is the place where the notes of the camera have to be.
pub fn lay_out(
    order: Order,
    mut list: Vec<Entry>,
    start: usize,
    still: Option<usize>,
) -> (usize, Vec<u8>) {
    let has = |list: &[Entry], part| list.iter().any(|entry| entry.part == part);
    let link = |part, number| Entry {
        part,
        number,
        kind: LONG,
        // Written once it is known.
        bytes: vec![0; 4],
        place: None,
    };
    if has(&list, Part::Interop) {
        list.push(link(Part::Capture, INTEROP));
    }
    if has(&list, Part::Capture) {
        list.push(link(Part::Image, CAPTURE));
    }
    if has(&list, Part::Place) {
        list.push(link(Part::Image, PLACE));
    }
    // Programs count on this order.
    list.sort_by_key(|entry| (entry.part, entry.number));
    list.dedup_by_key(|entry| (entry.part, entry.number));

    let is_still = |entry: &Entry| {
        still.is_some() && (entry.part, entry.number) == (Part::Capture, MAKER_NOTE)
    };
    let taken = list
        .iter()
        .find(|entry| is_still(entry))
        .zip(still)
        .map_or(0..0, |(entry, place)| place..place + entry.bytes.len());
    let mut next = start;
    let mut reserve = |length: usize| {
        let mut place = next.next_multiple_of(2);
        if place < taken.end && taken.start < place + length {
            place = taken.end.next_multiple_of(2);
        }
        next = place + length;
        place
    };

    let groups: Vec<(Part, Range<usize>)> =
        [Part::Image, Part::Capture, Part::Place, Part::Interop]
            .into_iter()
            .filter_map(|part| {
                let from = list.partition_point(|entry| entry.part < part);
                let until = list.partition_point(|entry| entry.part <= part);
                (from < until).then_some((part, from..until))
            })
            .collect();
    let places: Vec<(Part, usize)> = groups
        .iter()
        .map(|(part, entries)| (*part, reserve(2 + entries.len() * 12 + 4)))
        .collect();
    let place_of = |part| places.iter().find(|(of, _)| *of == part).map(|(_, at)| *at);

    let mut all = Vec::new();
    let mut put = |place: usize, bytes: &[u8]| {
        let from = place - start;
        if all.len() < from + bytes.len() {
            all.resize(from + bytes.len(), 0);
        }
        all[from..from + bytes.len()].copy_from_slice(bytes);
    };
    for ((_, entries), (_, place)) in groups.iter().zip(&places) {
        let mut group = order.short(entries.len() as u16).to_vec();
        for entry in &list[entries.clone()] {
            let below = match (entry.part, entry.number) {
                (Part::Image, CAPTURE) => place_of(Part::Capture),
                (Part::Image, PLACE) => place_of(Part::Place),
                (Part::Capture, INTEROP) => place_of(Part::Interop),
                _ => None,
            };
            let count = entry.bytes.len() / size_of(entry.kind).unwrap_or(1);
            group.extend(order.short(entry.number));
            group.extend(order.short(entry.kind));
            group.extend(order.long(count as u32));
            if let Some(below) = below {
                group.extend(order.long(below as u32));
            } else if entry.bytes.len() <= 4 {
                let mut here = [0; 4];
                here[..entry.bytes.len()].copy_from_slice(&entry.bytes);
                group.extend(here);
            } else {
                let place = match still {
                    Some(place) if is_still(entry) => place,
                    _ => reserve(entry.bytes.len()),
                };
                put(place, &entry.bytes);
                group.extend(order.long(place as u32));
            }
        }
        // There is no other picture after this one.
        group.extend([0; 4]);
        put(*place, &group);
    }
    (place_of(Part::Image).unwrap_or(start), all)
}

/// The same values in another order of bytes. What is not numbers stays as it is.
pub fn in_order(entries: Entries, order: Order) -> Vec<Entry> {
    let mut list = entries.list;
    if entries.order != order {
        for entry in &mut list {
            let size = match entry.kind {
                3 | 8 => 2,
                // Those with two parts have them one after the other.
                4 | 5 | 9 | 10 | 11 | 13 => 4,
                12 => 8,
                _ => continue,
            };
            entry.bytes.chunks_exact_mut(size).for_each(<[u8]>::reverse);
        }
    }
    list
}

/// Puts zeros in the place of every JPEG that is inside a value.
fn hide_pictures(bytes: &mut [u8]) {
    let mut from = 0;
    while let Some(found) = memmem::find(&bytes[from..], b"\xFF\xD8\xFF") {
        let start = from + found;
        let end = start + picture_length(&bytes[start..]);
        bytes[start..end].fill(0);
        from = end.max(start + 1);
    }
}

/// The most bytes of a value in which nobody would find a copy of the picture.
const SMALL: usize = 1024;

/// Whether a value may have a small copy of the picture, in any form. The notes of a camera often do, and only its maker
/// knows how.
fn may_have_picture(entry: &Entry) -> bool {
    const TEXT: u16 = 2;
    // Those that Windows writes are texts in UTF-16.
    const OF_WINDOWS: RangeInclusive<u16> = 0x9C9B..=0x9C9F;
    let is_text = entry.kind == TEXT || (entry.part, entry.number) == (Part::Capture, COMMENT);
    if (entry.part, entry.number) == (Part::Capture, MAKER_NOTE) {
        true
    } else if is_text {
        is_code(&String::from_utf8_lossy(&entry.bytes))
    } else {
        entry.bytes.len() > SMALL
            && !(entry.part == Part::Image && OF_WINDOWS.contains(&entry.number))
    }
}

/// Whether a text has bytes written as letters and not words. They may be in short lines.
fn is_code(text: &str) -> bool {
    /// No word that people write is this long.
    const WORD: usize = 40;
    let mut length = 0;
    text.split_whitespace().any(|word| {
        length = if word.len() >= WORD {
            length + word.len()
        } else {
            0
        };
        length > SMALL
    })
}

/// How long the JPEG that starts here is, up to the end if it is cut. Zero if it is not one.
fn picture_length(bytes: &[u8]) -> usize {
    let mut at = 2;
    // It can have another one inside, so its parts are passed over one by one.
    while let Some([0xFF, kind, high, low]) = bytes.get(at..at + 4) {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        match kind {
            // The picture starts.
            0xDA => {
                let end = memmem::find(&bytes[at..], b"\xFF\xD9");
                return end.map_or(bytes.len(), |end| at + end + 2);
            }
            0xC0..=0xCF | 0xDB | 0xDD | 0xE0..=0xEF | 0xFE if length >= 2 => at += 2 + length,
            _ => return if at == 2 { 0 } else { at },
        }
    }
    bytes.len()
}

/// Changes only what is not true any more, and leaves the rest letter by letter. It also says whether the packet goes on
/// in other parts of the file, which are not read. Nothing if it cannot be understood.
fn xmp(packet: &[u8], [width, height]: Size, hides: bool) -> Option<(Vec<u8>, bool)> {
    let text = std::str::from_utf8(packet).ok()?;
    let text = text.trim_matches(['\0', '\u{FEFF}', ' ', '\r', '\n', '\t']);
    let options = ParsingOptions {
        nodes_limit: NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).ok()?;
    let new_value = |namespace: Option<&str>, name: &str| {
        Some(match (namespace?, name) {
            (TIFF, "Orientation") | (EXIF, "ColorSpace") => "1".to_owned(),
            (TIFF, "ImageWidth") | (EXIF, "PixelXDimension") => width.to_string(),
            (TIFF, "ImageLength") | (EXIF, "PixelYDimension") => height.to_string(),
            (PHOTOSHOP, "ICCProfile") => "sRGB IEC61966-2.1".to_owned(),
            _ => return None,
        })
    };
    let is_of_file = |namespace: Option<&str>| {
        namespace.is_some_and(|namespace| OF_THE_FILE.contains(&namespace))
    };

    let goes_on =
        |namespace: Option<&str>, name: &str| (namespace, name) == (Some(NOTE), "HasExtendedXMP");
    let mut is_partial = false;

    let mut changes: Vec<(Range<usize>, String)> = Vec::new();
    let descriptions = document
        .descendants()
        .filter(|node| node.has_tag_name((RDF, "Description")));
    for description in descriptions {
        for attribute in description.attributes() {
            is_partial |= goes_on(attribute.namespace(), attribute.name());
            let is_code = hides && is_code(attribute.value());
            is_partial |= is_code;
            if is_code || is_of_file(attribute.namespace()) {
                changes.push((attribute.range(), String::new()));
            } else if let Some(value) = new_value(attribute.namespace(), attribute.name()) {
                changes.push((attribute.range_value(), value));
            }
        }
        for property in description.children().filter(Node::is_element) {
            let name = property.tag_name();
            is_partial |= goes_on(name.namespace(), name.name());
            let is_code = hides && property.descendants().any(has_code);
            is_partial |= is_code;
            if is_code
                || is_of_file(name.namespace())
                || property.descendants().any(is_of_small_picture)
            {
                changes.push((property.range(), String::new()));
            } else if let (Some(value), Some(old)) = (
                new_value(name.namespace(), name.name()),
                property.first_child().filter(Node::is_text),
            ) {
                changes.push((old.range(), value));
            }
        }
    }
    changes.sort_by_key(|(range, _)| (range.start, usize::MAX - range.end));
    let mut changed = String::with_capacity(text.len());
    let mut from = 0;
    for (range, value) in changes {
        // One inside of what is already left out.
        if range.start < from {
            continue;
        }
        changed.push_str(text.get(from..range.start)?);
        changed.push_str(&value);
        from = range.end;
    }
    changed.push_str(text.get(from..)?);
    Some((changed.into_bytes(), is_partial))
}

fn has_code(node: Node) -> bool {
    let mut attributes = node.attributes();
    node.is_text() && node.text().is_some_and(is_code)
        || attributes.any(|attribute| is_code(attribute.value()))
}

fn is_of_small_picture(node: Node) -> bool {
    let is_small = |namespace: Option<&str>| namespace == Some(SMALL_PICTURES);
    is_small(node.tag_name().namespace())
        || node
            .attributes()
            .any(|attribute: Attribute| is_small(attribute.namespace()))
}

/// The records that describe the photo. The rest are about the file, and three of them are a small copy of the picture. It
/// also says whether something else was left out.
fn iptc(records: &[u8], hides: bool) -> (Vec<u8>, bool) {
    const OF_SMALL_PICTURE: Range<u8> = 200..203;
    /// The longest text that the standard allows.
    const TEXT: usize = 2000;
    let (mut kept, mut is_partial) = (Vec::new(), false);
    let mut rest = records;
    while let [0x1C, record, number, high, low, after @ ..] = rest {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // A longer one says the length of its length. None that people read has it.
        let Some((_, next)) = after.split_at_checked(length) else {
            break;
        };
        let whole = &rest[..rest.len() - next.len()];
        rest = next;
        let is_small_picture = *record == 2 && OF_SMALL_PICTURE.contains(number);
        if matches!(record, 1 | 2) && !is_small_picture {
            if hides && length > TEXT {
                is_partial = true;
            } else {
                kept.extend(whole);
            }
        }
    }
    (kept, is_partial)
}
