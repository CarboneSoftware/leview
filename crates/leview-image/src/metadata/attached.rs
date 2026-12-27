//! What some phones leave in a photo after its picture: a short video, how much brighter each part is on a screen with more
//! light, or how far each part is. Only what is really in the file counts: many programs take it away and leave the text that announces it.

use leview_core::formats::FormatId;
use leview_core::ipc::Attached;
use memchr::memmem;

/// Pictures after the first one that are looked at.
const PICTURES: usize = 32;

/// What a file that could be opened has, each thing once.
pub fn find(bytes: &[u8], format: FormatId) -> Vec<Attached> {
    let [has_video, has_light, has_depth] = match format {
        FormatId::Jpeg => {
            let (picture, rest) = bytes.split_at(end_of_jpeg(bytes).unwrap_or(bytes.len()));
            [
                has_mp4(rest),
                has_after(picture, rest, says_light),
                has_after(picture, rest, says_depth) || has_depth_of_samsung(rest),
            ]
        }
        FormatId::Heic | FormatId::Avif => in_heif(bytes),
        _ => [false; 3],
    };
    let video = has_video.then_some(Attached::Video);
    let light = has_light.then_some(Attached::Hdr);
    let depth = has_depth.then_some(Attached::Depth);
    [video, light, depth].into_iter().flatten().collect()
}

/// The parts of the formats that are made of boxes, each one with its length and its name.
pub fn boxes(bytes: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let (length, after) = rest.split_first_chunk::<4>()?;
        let (name, after) = after.split_first_chunk::<4>()?;
        let (start, length) = match u32::from_be_bytes(*length) {
            // Until the end.
            0 => (8, rest.len()),
            // It is after the name.
            1 => (
                16,
                usize::try_from(u64::from_be_bytes(*after.first_chunk()?)).ok()?,
            ),
            length => (8, length as usize),
        };
        let content = rest.get(start..length)?;
        rest = &rest[length..];
        Some((name, content))
    })
}

/// Where the first picture of a file ends. Nothing if it is cut.
fn end_of_jpeg(bytes: &[u8]) -> Option<usize> {
    let mut at = bytes.starts_with(b"\xFF\xD8").then_some(2)?;
    loop {
        // Between the segments there may be the pixels of a scan, where a 0xFF is followed by a zero.
        at += memchr::memchr(0xFF, bytes.get(at..)?)?;
        match *bytes.get(at + 1)? {
            0xD9 => return Some(at + 2),
            0xFF => at += 1,
            0x00 | 0x01 | 0xD0..=0xD8 => at += 2,
            _ => {
                let length = u16::from_be_bytes(*bytes.get(at + 2..)?.first_chunk()?);
                at += 2 + usize::from(length.max(2));
            }
        }
    }
}

/// Whether a video starts somewhere. Samsung and Google put different things before it.
fn has_mp4(bytes: &[u8]) -> bool {
    memmem::find_iter(bytes, b"ftyp").any(|name| {
        let start = name.checked_sub(4);
        let length = start.and_then(|start| bytes.get(start..)?.first_chunk());
        // It has a name of four letters, a number and more names.
        length.is_some_and(|length| (16..=512).contains(&u32::from_be_bytes(*length)))
    })
}

/// Whether one of the pictures after the first one is of that kind. A smaller copy says nothing.
fn has_after(picture: &[u8], rest: &[u8], says: fn(&[u8]) -> bool) -> bool {
    let others = memmem::find_iter(rest, b"\xFF\xD8\xFF").take(PICTURES);
    others
        .map(|start| head_of_jpeg(&rest[start..]))
        .any(|head| {
            says(head)
                // Some have it only in the first one, which says that the other one is that.
                || (!has_small_copy_mark(picture) && says(head_of_jpeg(picture)))
        })
}

/// What goes before the pixels.
fn head_of_jpeg(bytes: &[u8]) -> &[u8] {
    let mut at = 2;
    while let Some([0xFF, kind, high, low]) = bytes.get(at..at + 4) {
        if matches!(kind, 0xDA | 0xD9) {
            break;
        }
        at += 2 + usize::from(u16::from_be_bytes([*high, *low]));
    }
    &bytes[..at.min(bytes.len())]
}

/// The names that Adobe and Google, Apple, and the ISO standard give to it.
fn says_light(head: &[u8]) -> bool {
    [
        &b"http://ns.adobe.com/hdr-gain-map/1.0/"[..],
        b"http://ns.apple.com/HDRGainMap/1.0/",
        b"urn:iso:std:iso:ts:21496:-1",
    ]
    .iter()
    .any(|name| memmem::find(head, name).is_some())
}

/// The names that Google and Apple give to a depth map.
fn says_depth(head: &[u8]) -> bool {
    [
        &b"http://ns.google.com/photos/dd/1.0/depthmap/"[..],
        b"http://ns.apple.com/depthData/1.0/",
    ]
    .iter()
    .any(|name| memmem::find(head, name).is_some())
}

/// Samsung puts names before what it adds, and its map is not a picture.
fn has_depth_of_samsung(rest: &[u8]) -> bool {
    memmem::find(rest, b"DualShot_DepthMap").is_some()
}

/// Whether the list of pictures of the file has only smaller copies.
fn has_small_copy_mark(picture: &[u8]) -> bool {
    const LIST: &[u8] = b"MPF\0";
    /// The kinds for a screen of high definition and of a television, and the number of their value.
    const SMALL: [u32; 2] = [0x01_0001, 0x01_0002];
    const ENTRIES: u16 = 0xB002;
    const ENTRY: usize = 16;
    let head = head_of_jpeg(picture);
    let Some(start) = memmem::find(head, LIST).map(|at| at + LIST.len()) else {
        return false;
    };
    let mut list = std::io::Cursor::new(&head[start..]);
    let Some(values) = super::entries::read(&mut list) else {
        return false;
    };
    let entries = values.list.iter().find(|entry| entry.number == ENTRIES);
    let mut kinds = entries
        .into_iter()
        .flat_map(|entry| entry.bytes.as_chunks::<ENTRY>().0.iter().skip(1))
        .map(|entry| values.order.number(&entry[..4]) as u32 & 0xFF_FFFF)
        .peekable();
    kinds.peek().is_some() && kinds.all(|kind| SMALL.contains(&kind))
}

/// Whether there is a video, more light and a depth map.
fn in_heif(bytes: &[u8]) -> [bool; 3] {
    let [mut has_video, mut has_light, mut has_depth] = [false; 3];
    for (name, content) in boxes(bytes) {
        match name {
            b"mpvd" => has_video = true,
            b"meta" => {
                // That of Apple is a picture with this name, and the one of the standard an item of its own kind, which
                // comes after its version and its number.
                has_light = memmem::find(content, b"urn:com:apple:photo:2020:aux:hdrgainmap")
                    .is_some()
                    || memmem::find_iter(content, b"infe").any(|item| {
                        [12, 14].iter().any(|after| {
                            content.get(item + after..item + after + 4) == Some(b"tmap")
                        })
                    });
                has_depth = [
                    &b"urn:mpeg:hevc:2015:auxid:2\0"[..],
                    b"urn:mpeg:mpegB:cicp:systems:auxiliary:depth",
                ]
                .iter()
                .any(|name| memmem::find(content, name).is_some());
            }
            _ => {}
        }
    }
    [has_video, has_light, has_depth]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(kind: u8, content: &[u8]) -> Vec<u8> {
        let mut all = vec![0xFF, kind];
        all.extend((content.len() as u16 + 2).to_be_bytes());
        all.extend(content);
        all
    }

    /// With two scans, a zero after a 0xFF and a restart among its pixels.
    fn jpeg(segments: &[Vec<u8>]) -> Vec<u8> {
        let mut all = b"\xFF\xD8".to_vec();
        all.extend(segments.concat());
        for _ in 0..2 {
            all.extend(segment(0xDA, b"scan"));
            all.extend(b"ab\xFF\0c\xFF\xD3d");
        }
        all.extend(b"\xFF\xD9");
        all
    }

    fn app(text: &str) -> Vec<u8> {
        segment(0xE1, text.as_bytes())
    }

    const VIDEO: &[u8] = b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom\0\0\0\x08moov";
    const ADOBE: &str = "http://ns.adobe.com/hdr-gain-map/1.0/";

    /// The list of two pictures, where the second one is of that kind.
    fn list(kind: u32) -> Vec<u8> {
        let mut content =
            b"MPF\0MM\0\x2A\0\0\0\x08\0\x01\xB0\x02\0\x07\0\0\0\x20\0\0\0\x1A\0\0\0\0".to_vec();
        for kind in [0x2003_0000, kind] {
            content.extend(kind.to_be_bytes());
            content.extend([0; 12]);
        }
        segment(0xE2, &content)
    }

    #[test]
    fn a_video_and_more_light_are_found_after_the_picture() {
        let find = |parts: &[&[u8]]| find(&parts.concat(), FormatId::Jpeg);
        let none: [Attached; 0] = [];
        let plain = jpeg(&[app("a photo")]);
        let light = jpeg(&[app(ADOBE)]);
        assert_eq!(find(&[&plain, VIDEO]), [Attached::Video]);
        assert_eq!(
            find(&[&plain, b"MotionPhoto_Data", VIDEO, b"SEFT"]),
            [Attached::Video]
        );
        for name in [
            ADOBE,
            "http://ns.apple.com/HDRGainMap/1.0/",
            "urn:iso:std:iso:ts:21496:-1",
        ] {
            assert_eq!(find(&[&plain, &jpeg(&[app(name)])]), [Attached::Hdr]);
        }
        assert_eq!(
            find(&[&light, &light, VIDEO]),
            [Attached::Video, Attached::Hdr]
        );
        let depth = "http://ns.google.com/photos/dd/1.0/depthmap/";
        for (first, second) in [("a", "http://ns.apple.com/depthData/1.0/"), (depth, "b")] {
            assert_eq!(
                find(&[&jpeg(&[app(first)]), &jpeg(&[app(second)])]),
                [Attached::Depth]
            );
        }
        assert_eq!(
            find(&[&plain, b"DualShot_DepthMap_1", &[7; 9]]),
            [Attached::Depth]
        );
        assert_eq!(find(&[&jpeg(&[app(depth)])]), none);
        // Only the first one says it.
        assert_eq!(find(&[&light, &plain]), [Attached::Hdr]);

        // A normal photo: alone, with a smaller copy, or with what is left of what somebody took away.
        assert_eq!(find(&[&plain]), none);
        let listed = |kind| jpeg(&[app(ADOBE), list(kind)]);
        assert_eq!(find(&[&jpeg(&[list(0x01_0001)]), &plain]), none);
        assert_eq!(find(&[&listed(0x01_0002), &plain]), none);
        assert_eq!(find(&[&listed(0), &plain]), [Attached::Hdr]);
        assert_eq!(find(&[&light]), none);
        assert_eq!(find(&[&plain, b"ftyp and other words"]), none);
        // What is inside the picture is not after it.
        let inside = [&plain[..], &light, VIDEO].concat();
        assert_eq!(find(&[&jpeg(&[segment(0xE1, &inside)])]), none);
    }

    #[test]
    fn those_of_heic_are_in_its_boxes() {
        let part = |name: &[u8; 4], content: &[u8]| {
            let mut all = (content.len() as u32 + 8).to_be_bytes().to_vec();
            all.extend(name);
            all.extend(content);
            all
        };
        let file = |parts: &[Vec<u8>]| find(&parts.concat(), FormatId::Heic);
        let start = part(b"ftyp", b"heic\0\0\0\0");
        let plain = part(b"meta", b"\0\0\0\0 hvc1 tmap");
        let none: [Attached; 0] = [];
        assert_eq!(file(&[start.clone(), plain.clone()]), none);
        let video = part(b"mpvd", VIDEO);
        assert_eq!(file(&[start.clone(), plain, video]), [Attached::Video]);
        let apple = part(b"meta", b"auxC urn:com:apple:photo:2020:aux:hdrgainmap\0");
        assert_eq!(file(&[start.clone(), apple]), [Attached::Hdr]);
        let item = part(b"infe", b"\x02\0\0\0\0\x05\0\0tmap\0");
        assert_eq!(
            file(&[start.clone(), part(b"meta", &item)]),
            [Attached::Hdr]
        );
        let depth = part(b"meta", b"auxC urn:mpeg:hevc:2015:auxid:2\0");
        assert_eq!(file(&[start, depth]), [Attached::Depth]);
    }

    #[test]
    fn a_broken_file_never_fails() {
        let whole = [
            &jpeg(&[app(ADOBE), list(0)])[..],
            &jpeg(&[app(ADOBE)]),
            VIDEO,
        ]
        .concat();
        for length in 0..whole.len() {
            find(&whole[..length], FormatId::Jpeg);
            find(&whole[length..], FormatId::Heic);
            let mut spoiled = whole.clone();
            spoiled[length] = 0xFF;
            find(&spoiled, FormatId::Jpeg);
        }
    }
}
