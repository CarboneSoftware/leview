//! The samples of the information panel, with all that they say about themselves, and `expected.json` with what the
//! panel shows for each one in English with the regional format of the United States. Everything in them is
//! invented: the devices, the people and the places.

use std::fs;
use std::io::BufWriter;
use std::path::Path;

use image::ImageFormat;
use serde_json::json;
use tiff::encoder::{TiffEncoder, colortype};
use tiff::tags::Tag;

use crate::fixtures::{card, crc32, jpeg, photo};
use crate::videos::ffmpeg;

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/"
 xmp:Rating="4">
<dc:subject><rdf:Bag><rdf:li>lago</rdf:li><rdf:li>otoño</rdf:li></rdf:Bag></dc:subject>
<dc:title><rdf:Alt><rdf:li xml:lang="x-default">Orilla</rdf:li><rdf:li xml:lang="en">Shore</rdf:li></rdf:Alt></dc:title>
</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#;

/// Makes them in `folder`.
pub fn make(folder: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    images(folder)?;
    videos(folder)?;
    songs(folder)?;
    let expected = serde_json::to_string_pretty(&expected())?;
    fs::write(folder.join("expected.json"), expected)?;
    Ok(())
}

fn images(folder: &Path) -> anyhow::Result<()> {
    let picture = card(640, 400);
    // It lies down in the file, so its size there is not the one that is seen.
    let lying = image::imageops::rotate270(&picture);
    let photo = jpeg(&lying, Some(photo_exif(-40.6512, -71.4087)), None)?;
    let photo = with_segments(
        &photo,
        &[
            (
                0xE1,
                [b"http://ns.adobe.com/xap/1.0/\0", XMP.as_bytes()].concat(),
            ),
            (
                0xED,
                press(&[(25, "patagonia"), (25, "bosque"), (90, "Villa Ficticia")]),
            ),
            (0xFE, b"Sample of Leview".to_vec()),
        ],
    );
    fs::write(folder.join("photo.jpg"), photo)?;
    // With a small copy of the picture, as cameras do.
    let small = image::imageops::thumbnail(&lying, 100, 160);
    let exif = with_preview(photo_exif(-40.6512, -71.4087), &jpeg(&small, None, None)?);
    fs::write(folder.join("preview.jpg"), jpeg(&lying, Some(exif), None)?)?;
    fs::write(folder.join("plain.jpg"), jpeg(&picture, None, None)?)?;
    phone_photos(folder, &picture)?;
    fs::write(
        folder.join("impossible-position.jpg"),
        jpeg(&picture, Some(photo_exif(200.0, -71.4087)), None)?,
    )?;

    // It tries to break the lines and to turn the direction of all that comes after it.
    let artist = format!(
        "\u{202E}Ana\r\n\r\n\u{2067}Ñandú {}",
        "larguísimo ".repeat(4_000)
    );
    let mut exif = Exif::default();
    exif.text(0, 0x010E, "First line\nSecond line\u{202E}")
        .text(0, 0x0110, &"W".repeat(3_000))
        .text(0, 0x013B, &artist);
    fs::write(
        folder.join("long-texts.jpg"),
        jpeg(&picture, Some(exif.bytes()), None)?,
    )?;

    let file = BufWriter::new(fs::File::create(folder.join("pages.tif"))?);
    let mut encoder = TiffEncoder::new(file)?;
    for (number, page) in [picture.clone(), card(320, 200), card(200, 320)]
        .iter()
        .enumerate()
    {
        let mut image = encoder.new_image::<colortype::RGB8>(page.width(), page.height())?;
        let title = format!("Page {} of the notebook", number + 1);
        image
            .encoder()
            .write_tag(Tag::ImageDescription, &title[..])?;
        image.write_data(page)?;
    }

    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png)?;
    let png = png.into_inner();
    // After its header, which has 33 bytes.
    let (start, rest) = png.split_at(33);
    let texts = [
        chunk(b"tEXt", b"Author\0Ana \xD1and\xFA"),
        chunk(
            b"iTXt",
            "Description\0\0\0es\0Descripción\0Una carta de colores".as_bytes(),
        ),
    ];
    fs::write(
        folder.join("texts.png"),
        [start, &texts.concat(), rest].concat(),
    )?;
    Ok(())
}

/// A photo with a video after it, one with its light, one with its depth, and a normal one with a smaller copy. Also a TIFF with layers.
fn phone_photos(folder: &Path, picture: &image::RgbImage) -> anyhow::Result<()> {
    const LIGHT: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/" hdrgm:Version="1.0" hdrgm:GainMapMax="2"/></rdf:RDF></x:xmpmeta>"#;
    const DEPTH: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:depthData="http://ns.apple.com/depthData/1.0/" depthData:Quality="high"/></rdf:RDF></x:xmpmeta>"#;
    const MOVES: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" GCamera:MotionPhoto="1" GCamera:MotionPhotoVersion="1"/></rdf:RDF></x:xmpmeta>"#;
    let xmp = |text: &str| {
        let name = b"http://ns.adobe.com/xap/1.0/\0";
        (0xE1, [name, text.as_bytes()].concat())
    };
    let small = image::imageops::thumbnail(picture, 160, 100);
    let small = jpeg(&small, None, None)?;
    let photo = jpeg(picture, None, None)?;

    let video = fs::read(folder.with_file_name("video").join("h264-aac.mp4"))?;
    let moves = with_segments(&photo, &[xmp(MOVES)]);
    fs::write(folder.join("motion.jpg"), [moves, video].concat())?;

    // A picture of the kind that is not said, and one for a screen of high definition.
    let light = with_segments(&small, &[xmp(LIGHT)]);
    fs::write(
        folder.join("gain-map.jpg"),
        with_second(&photo, &[xmp(LIGHT)], &light, 0),
    )?;
    let depth = with_segments(&small, &[xmp(DEPTH)]);
    fs::write(
        folder.join("depth.jpg"),
        with_second(&photo, &[], &depth, 0),
    )?;
    fs::write(
        folder.join("second-preview.jpg"),
        with_second(&photo, &[], &small, 0x01_0001),
    )?;

    let mut encoder =
        TiffEncoder::new(BufWriter::new(fs::File::create(folder.join("layers.tif"))?))?;
    let mut image = encoder.new_image::<colortype::RGB8>(picture.width(), picture.height())?;
    let layers = b"Adobe Photoshop Document Data Block\08BIMLayr\0\0\0\x04\0\0\0\0";
    image
        .encoder()
        .write_tag(Tag::Unknown(37_724), &layers[..])?;
    image.write_data(picture)?;
    Ok(())
}

/// Puts another JPEG after the first one, with the list that says where it is (CIPA DC-007).
fn with_second(photo: &[u8], segments: &[(u8, Vec<u8>)], second: &[u8], kind: u32) -> Vec<u8> {
    let list = |first: usize, place: usize| {
        let mut list = b"MPF\0MM\0\x2A\0\0\0\x08\0\x03".to_vec();
        list.extend(b"\xB0\0\0\x07\0\0\0\x040100");
        list.extend(b"\xB0\x01\0\x04\0\0\0\x01\0\0\0\x02");
        // 32 bytes, after the list.
        list.extend(b"\xB0\x02\0\x07\0\0\0\x20\0\0\0\x32\0\0\0\0");
        for (kind, length, place) in [(0x2003_0000, first, 0), (kind, second.len(), place)] {
            for number in [kind, length as u32, place as u32, 0] {
                list.extend(number.to_be_bytes());
            }
        }
        (0xE2, list)
    };
    let write = |first, place| {
        let mut all = vec![list(first, place)];
        all.extend(segments.iter().cloned());
        with_segments(photo, &all)
    };
    let length = write(0, 0).len();
    // Its place counts from the list, after the first mark, the mark of the segment, its length and its name.
    let mut whole = write(length, length - (2 + 4 + 4));
    whole.extend(second);
    whole
}

fn videos(folder: &Path) -> anyhow::Result<()> {
    let part = folder.join("part");
    fs::create_dir_all(&part)?;
    let subtitles = part.join("subtitles.srt");
    fs::write(&subtitles, "1\n00:00:00,500 --> 00:00:02,000\nHola\n")?;
    let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=3";
    let surround = "sine=frequency=440:sample_rate=48000:duration=3,pan=5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0";
    let stereo = "sine=frequency=330:sample_rate=44100:duration=3,pan=stereo|c0=c0|c1=c0";
    ffmpeg(
        "",
        &[&subtitles],
        &format!(
            "-f lavfi -i {picture} -f lavfi -i {surround} -f lavfi -i {stereo} \
             -map 1:v -map 2:a -map 3:a -map 0:s -map 0:s -map_metadata -1 \
             -c:v libx264 -pix_fmt yuv420p -c:a:0 ac3 -c:a:1 aac -c:s:0 subrip -c:s:1 ass \
             -metadata:s:a:0 language=eng -metadata:s:s:0 language=spa -t 3"
        ),
        &folder.join("tracks.mkv"),
    )?;

    let upright = part.join("upright.mp4");
    ffmpeg(
        "",
        &[],
        "-f lavfi -i testsrc2=size=640x360:rate=30:duration=3 \
         -f lavfi -i sine=frequency=440:sample_rate=48000:duration=3 \
         -c:v libx264 -pix_fmt yuv420p -c:a aac",
        &upright,
    )?;
    ffmpeg(
        "-display_rotation 90",
        &[&upright],
        "-c copy -movflags use_metadata_tags -metadata com.apple.quicktime.make=Aurora \
         -metadata com.apple.quicktime.model=Phone-3 \
         -metadata com.apple.quicktime.creationdate=2026-11-04T18:42:00-0300 \
         -metadata com.apple.quicktime.location.ISO6709=-41.1335-071.3103+782.000/",
        &folder.join("phone.mov"),
    )?;
    ffmpeg(
        "",
        &[&upright],
        "-c copy -metadata creation_time=2026-11-04T21:42:00Z -metadata location=-41.1335-071.3103/",
        &folder.join("phone.mp4"),
    )?;
    ffmpeg(
        "",
        &[&upright],
        "-c copy -metadata location=+200.0000+009.0000/",
        &folder.join("impossible-position.mp4"),
    )?;
    fs::remove_dir_all(part)?;
    Ok(())
}

fn songs(folder: &Path) -> anyhow::Result<()> {
    let tone = Path::new("sine=frequency=440:sample_rate=44100:duration=3");
    let tags = folder.join("tags.txt");
    fs::write(
        &tags,
        ";FFMETADATA1\ntitle=Sal en las ventanas\nartist=Los Faroles\nalbum=Costa sur\n\
         album_artist=Varios\ntrack=2/12\ndate=2019\ngenre=Folk\ncomposer=Ana Ñandú\n\
         copyright=2019 Sello Ficticio\nlyrics=Primera línea\\\nSegunda línea\n",
    )?;
    for (name, args) in [
        ("tagged.mp3", "-c:a libmp3lame -b:a 192k -id3v2_version 3"),
        ("tagged.flac", "-c:a flac -sample_fmt s16"),
        ("tagged.wma", "-c:a wmav2 -b:a 128k"),
    ] {
        ffmpeg(
            "-f lavfi",
            &[tone],
            &format!(
                "-i {} -map 0:a -map_metadata 1 -fflags +bitexact -ac 2 {args}",
                name_of(&tags)?
            ),
            &folder.join(name),
        )?;
    }
    ffmpeg(
        "-f lavfi",
        &[tone],
        "-map_metadata -1 -fflags +bitexact -flags:a +bitexact -ac 1 -c:a pcm_s16le",
        &folder.join("untagged.wav"),
    )?;
    fs::remove_file(tags)?;
    Ok(())
}

/// What the panel shows, by its labels. What changes with each copy of the file, such as its size, is not here.
fn expected() -> serde_json::Value {
    let photo = |coordinates: Option<&str>, all: serde_json::Value| {
        let mut shown = json!({
            "Dimensions": "640 × 400 px",
            "Format": "JPEG",
            "Colour depth": "24 bits",
            "Date taken": "7/11/2026 6:12 AM",
            "Camera": "Aurora X100",
            "Lens": "Aurora 35mm F2",
            "Aperture": "f/5.6",
            "Exposure": "1/60 s",
            "ISO": "400",
            "Focal length": "35 mm",
        });
        shown["Coordinates"] = coordinates.into();
        shown["All metadata"] = all;
        shown
    };
    let exif = json!({
        "Artist": "Ana Ñandú",
        "Color space": "sRGB",
        "Exposure bias value": "-0.3333 EV",
        "Flash": "fired, no return light detection function, auto",
        "GPS altitude": "782 meters above sea level",
        "Orientation": "row 0 at right and column 0 at top",
        "Software": "Leview fixtures",
        "User comment": "Una nota",
        "White balance": "auto white balance",
        "Windows title": "Orilla del lago",
    });
    let mut all = exif.clone();
    for (name, value) in [
        ("Comment", "Sample of Leview"),
        ("IPTC city", "Villa Ficticia"),
        ("IPTC keywords", "patagonia, bosque"),
        ("XMP rating", "4"),
        ("XMP subject", "lago, otoño"),
        ("XMP title", "Orilla"),
    ] {
        all[name] = value.into();
    }
    // The picture of this one is upright, but it says that it must be turned.
    let mut impossible = photo(None, exif);
    impossible["Dimensions"] = "400 × 640 px".into();
    let recording = |date: Option<&str>, device: Option<&str>, place: Option<&str>| json!({ "Date": date, "Device": device, "Location": place });
    let song = |format: &str, codec: &str, bit_rate: &str, all: serde_json::Value| {
        json!({
            "Duration": "0:03",
            "Format": format,
            "Codec": codec,
            "Bit rate": bit_rate,
            "Sample rate": "44.1 kHz",
            "Channels": "Stereo",
            "Title": "Sal en las ventanas",
            "Artist": "Los Faroles",
            "Album": "Costa sur",
            "Album artist": "Varios",
            "Track": "2/12",
            "Year": "2019",
            "Genre": "Folk",
            "All metadata": all,
        })
    };
    let tags = json!({
        "Composer": "Ana Ñandú",
        "Copyright": "2019 Sello Ficticio",
        "Lyrics": "Primera línea Segunda línea",
    });
    json!({
        "photo.jpg": photo(Some("-40.6512, -71.4087"), all),
        "impossible-position.jpg": impossible,
        "plain.jpg": {
            "Dimensions": "640 × 400 px",
            "Format": "JPEG",
            "Colour depth": "24 bits",
        },
        "pages.tif": {
            "Dimensions": "640 × 400 px",
            "Pages": "3 (showing the first)",
            "Format": "TIFF",
            "Colour depth": "24 bits",
            "All metadata": { "Image description": "Page 1 of the notebook" },
        },
        "texts.png": {
            "Dimensions": "640 × 400 px",
            "Format": "PNG",
            "Colour depth": "24 bits",
            "All metadata": { "Author": "Ana Ñandú", "Description": "Una carta de colores" },
        },
        "tracks.mkv": {
            "Duration": "0:03",
            "Container": "Matroska (MKV)",
            "Resolution": "1,280 × 720 px",
            "Frame rate": "23.976 fps",
            "Video codec": "H.264",
            "Audio": {
                "1 · English": { "Codec": "AC-3", "Channels": "5.1", "Sample rate": "48 kHz" },
                "2 · No language": { "Codec": "AAC", "Channels": "Stereo", "Sample rate": "44.1 kHz" },
            },
            "Subtitles": { "1 · Spanish": "SubRip", "2 · No language": "ASS" },
        },
        "phone.mov": {
            "Container": "MOV",
            "Resolution": "360 × 640 px",
            "Frame rate": "30 fps",
            "Recording": recording(
                Some("11/4/2026 6:42 PM"),
                Some("Aurora Phone-3"),
                Some("-41.1335, -71.3103"),
            ),
        },
        "phone.mp4": {
            "Container": "MP4",
            "Resolution": "640 × 360 px",
            // Its date is in universal time, so it is shown in that of each computer.
            "Recording": recording(Some("2026-11-04T21:42:00Z"), None, Some("-41.1335, -71.3103")),
        },
        "impossible-position.mp4": {
            "Container": "MP4",
            "Recording": recording(None, None, None),
        },
        "tagged.mp3": song("MP3", "MP3", "192 kb/s", tags.clone()),
        "tagged.flac": song("FLAC", "FLAC", "146 kb/s", tags.clone()),
        "tagged.wma": song("WMA", "WMA", "128 kb/s", tags),
        "untagged.wav": {
            "Duration": "0:03",
            "Format": "WAV",
            "Codec": "PCM",
            "Bit rate": "706 kb/s",
            "Sample rate": "44.1 kHz",
            "Channels": "Mono",
        },
    })
}

fn name_of(path: &Path) -> anyhow::Result<&str> {
    let text = path
        .to_str()
        .filter(|text| !text.contains(char::is_whitespace));
    text.ok_or_else(|| anyhow::anyhow!("{} has spaces in its name", path.display()))
}

/// How the invented photo was taken.
pub fn photo_exif(latitude: f64, longitude: f64) -> Vec<u8> {
    // Degrees, minutes and hundredths of a second.
    let parts = |number: f64| {
        let seconds = (number.abs() * 360_000.0).round() as u32;
        [
            (seconds / 360_000, 1),
            (seconds / 6_000 % 60, 1),
            (seconds % 6_000, 100),
        ]
    };
    let side = |number: f64, [positive, negative]: [&'static str; 2]| {
        if number < 0.0 { negative } else { positive }
    };
    let title: Vec<u8> = "Orilla del lago\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let comment: Vec<u8> = "Una nota"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut exif = Exif::default();
    exif.text(0, 0x010F, "Aurora")
        .text(0, 0x0110, "Aurora X100")
        .short(0, 0x0112, 6)
        .text(0, 0x0131, "Leview fixtures")
        .text(0, 0x013B, "Ana Ñandú")
        .add(0, 0x9C9B, 1, title.len(), title)
        .ratio(1, 0x829A, &[(10, 600)])
        .ratio(1, 0x829D, &[(56, 10)])
        .short(1, 0x8827, 400)
        .text(1, 0x9003, "2026:07:11 06:12:00")
        .add(
            1,
            0x9204,
            10,
            1,
            [(-1_i32).to_be_bytes(), 3_i32.to_be_bytes()].concat(),
        )
        .short(1, 0x9209, 0x19)
        .ratio(1, 0x920A, &[(35, 1)])
        // What only the camera understands.
        .add(1, 0x927C, 7, 600, vec![0xAB; 600])
        .add(
            1,
            0x9286,
            7,
            8 + comment.len(),
            [&b"UNICODE\0"[..], &comment].concat(),
        )
        .short(1, 0xA001, 1)
        .short(1, 0xA403, 0)
        .text(1, 0xA434, "Aurora 35mm F2")
        .text(2, 1, side(latitude, ["N", "S"]))
        .ratio(2, 2, &parts(latitude))
        .text(2, 3, side(longitude, ["E", "W"]))
        .ratio(2, 4, &parts(longitude))
        .add(2, 5, 1, 1, vec![0])
        .ratio(2, 6, &[(782, 1)]);
    exif.bytes()
}

/// A block of EXIF. Its three parts are the picture, how it was taken and where.
#[derive(Default)]
struct Exif([Vec<Value>; 3]);

struct Value {
    tag: u16,
    kind: u16,
    count: usize,
    bytes: Vec<u8>,
}

impl Exif {
    fn add(&mut self, part: usize, tag: u16, kind: u16, count: usize, bytes: Vec<u8>) -> &mut Self {
        self.0[part].push(Value {
            tag,
            kind,
            count,
            bytes,
        });
        self
    }

    fn text(&mut self, part: usize, tag: u16, text: &str) -> &mut Self {
        self.add(part, tag, 2, text.len() + 1, format!("{text}\0").into())
    }

    fn short(&mut self, part: usize, tag: u16, number: u16) -> &mut Self {
        self.add(part, tag, 3, 1, number.to_be_bytes().to_vec())
    }

    fn ratio(&mut self, part: usize, tag: u16, numbers: &[(u32, u32)]) -> &mut Self {
        let bytes = numbers
            .iter()
            .flat_map(|(above, below)| [above.to_be_bytes(), below.to_be_bytes()])
            .flatten();
        self.add(part, tag, 5, numbers.len(), bytes.collect())
    }

    fn bytes(&mut self) -> Vec<u8> {
        const HEAD: usize = 8;
        let size = |values: &[Value]| 2 + values.len() * 12 + 4;
        // The two pointers come last in the first part, which has to be in order.
        let starts = {
            let first = size(&self.0[0]) + 24;
            let second = size(&self.0[1]);
            [HEAD, HEAD + first, HEAD + first + second]
        };
        for (tag, start) in [(0x8769, starts[1]), (0x8825, starts[2])] {
            self.add(0, tag, 4, 1, (start as u32).to_be_bytes().to_vec());
        }
        let mut place = starts[2] + size(&self.0[2]);
        let mut all = b"MM\0\x2A\0\0\0\x08".to_vec();
        let mut far = Vec::new();
        for values in &mut self.0 {
            values.sort_by_key(|value| value.tag);
            all.extend((values.len() as u16).to_be_bytes());
            for value in values {
                all.extend(value.tag.to_be_bytes());
                all.extend(value.kind.to_be_bytes());
                all.extend((value.count as u32).to_be_bytes());
                if value.bytes.len() <= 4 {
                    let mut here = value.bytes.clone();
                    here.resize(4, 0);
                    all.extend(here);
                } else {
                    all.extend((place as u32).to_be_bytes());
                    far.extend(&value.bytes);
                    // Each one starts in an even place.
                    far.resize(far.len().next_multiple_of(2), 0);
                    place += value.bytes.len().next_multiple_of(2);
                }
            }
            all.extend([0; 4]);
        }
        all.extend(far);
        all
    }
}

/// A photo of 300 dots per inch with a number plate and a line of small letters that somebody will want to hide. It has
/// several smaller copies of itself: in its metadata, in the notes of the camera and after its end.
pub fn plate(path: &Path) -> anyhow::Result<()> {
    let mut picture = photo(1200, 900);
    let mut box_of = |[left, top, width, height]: [u32; 4], colour| {
        for y in top..top + height {
            for x in left..left + width {
                picture.put_pixel(x, y, image::Rgb(colour));
            }
        }
    };
    box_of([360, 500, 420, 100], [235, 235, 230]);
    box_of([360, 640, 400, 40], [250, 250, 250]);
    write(&mut picture, [390, 518], 9, "LV 2043");
    // 21 pixels high, as printed letters.
    write(&mut picture, [380, 650], 3, "VILLA 2043");
    let copy = |width, height| image::imageops::thumbnail(&picture, width, height);
    let small = jpeg(&copy(400, 300), None, None)?;
    // As some cameras do, without the first byte that all pictures have.
    let notes = [
        b"Leview\0\0".as_slice(),
        &[0],
        &small[1..12_000.min(small.len())],
    ]
    .concat();
    let mut exif = Exif::default();
    exif.text(0, 0x0110, "Aurora X100")
        .ratio(0, 0x011A, &[(300, 1)])
        .ratio(0, 0x011B, &[(300, 1)])
        .short(0, 0x0128, 2)
        .text(1, 0x9003, "2026:07:11 06:12:00")
        .add(1, 0x927C, 7, notes.len(), notes);
    let exif = with_preview(exif.bytes(), &small);
    let codes = hexadecimal(copy(100, 75).as_raw());
    let xmp = format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:own="http://example.com/copy/"><dc:creator>Ana Ñandú</dc:creator><own:Copy>{codes}</own:Copy></rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let name = b"http://ns.adobe.com/xap/1.0/\0";
    let photo = jpeg(&picture, Some(exif), None)?;
    let segments = [(0xE1, [name, xmp.as_bytes()].concat())];
    fs::write(path, with_second(&photo, &segments, &small, 0x01_0001))?;
    Ok(())
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes with letters of 5 by 7 points, each one of so many pixels.
fn write(picture: &mut image::RgbImage, [left, top]: [u32; 2], point: u32, text: &str) {
    for (place, letter) in text.chars().enumerate() {
        // The rows from the highest one, with the first point in the highest bit of five.
        let rows: [u8; 7] = match letter {
            'A' => [14, 17, 17, 31, 17, 17, 17],
            'I' => [14, 4, 4, 4, 4, 4, 14],
            'L' => [16, 16, 16, 16, 16, 16, 31],
            'V' => [17, 17, 17, 17, 17, 10, 4],
            '0' => [14, 17, 19, 21, 25, 17, 14],
            '2' => [14, 17, 1, 2, 4, 8, 31],
            '3' => [31, 2, 4, 2, 1, 17, 14],
            '4' => [2, 6, 10, 18, 31, 2, 2],
            _ => [0; 7],
        };
        for y in 0..7 * point {
            for x in 0..5 * point {
                if rows[(y / point) as usize] >> (4 - x / point) & 1 == 1 {
                    let x = left + place as u32 * 6 * point + x;
                    picture.put_pixel(x, top + y, image::Rgb([20, 20, 20]));
                }
            }
        }
    }
}

/// Adds to a block of EXIF a second picture, which is a JPEG.
fn with_preview(mut exif: Vec<u8>, jpeg: &[u8]) -> Vec<u8> {
    // The first part starts after the header, and its last four bytes say where the next one is.
    let count = usize::from(u16::from_be_bytes([exif[8], exif[9]]));
    let next = exif.len() as u32;
    exif[10 + count * 12..][..4].copy_from_slice(&next.to_be_bytes());
    let values = [
        (0x0201_u16, next + 2 + 2 * 12 + 4),
        (0x0202, jpeg.len() as u32),
    ];
    exif.extend([0, 2]);
    for (tag, value) in values {
        exif.extend(tag.to_be_bytes());
        // One number of four bytes.
        exif.extend([0, 4, 0, 0, 0, 1]);
        exif.extend(value.to_be_bytes());
    }
    exif.extend([0; 4]);
    exif.extend(jpeg);
    exif
}

/// Puts more segments after the mark with which a JPEG starts.
fn with_segments(jpeg: &[u8], segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let (start, rest) = jpeg.split_at(2);
    let mut all = start.to_vec();
    for (kind, bytes) in segments {
        all.extend([0xFF, *kind]);
        all.extend((bytes.len() as u16 + 2).to_be_bytes());
        all.extend(bytes);
    }
    all.extend(rest);
    all
}

/// The resources of Photoshop with only the records of the press.
fn press(records: &[(u8, &str)]) -> Vec<u8> {
    let mut texts = b"\x1C\x01\x5A\0\x03\x1B%G".to_vec();
    for (number, text) in records {
        texts.extend([0x1C, 2, *number]);
        texts.extend((text.len() as u16).to_be_bytes());
        texts.extend(text.as_bytes());
    }
    let mut all = b"Photoshop 3.0\0".to_vec();
    for (kind, bytes) in [(0x03ED_u16, &[0; 16][..]), (0x0404, &texts)] {
        all.extend(b"8BIM");
        all.extend(kind.to_be_bytes());
        all.extend([0; 2]);
        all.extend((bytes.len() as u32).to_be_bytes());
        all.extend(bytes);
        all.resize(all.len() + bytes.len() % 2, 0);
    }
    all
}

/// A part of a PNG.
fn chunk(kind: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let content = [&kind[..], bytes].concat();
    let mut all = (bytes.len() as u32).to_be_bytes().to_vec();
    all.extend(&content);
    all.extend(crc32(&content).to_be_bytes());
    all
}
