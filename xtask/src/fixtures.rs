//! `cargo xtask fixtures`: the sample files of the tests, in `target/fixtures`.
//!
//! Most are made here. Those of `fixtures/manifest.toml` are downloaded, because they need a tool that this
//! project does not have. None of them is in the repository.

use std::f32::consts::TAU;
use std::fs::{self, File};
use std::io::{BufWriter, Cursor};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::{
    Delay, DynamicImage, ExtendedColorType, Frame, ImageEncoder, ImageFormat, Rgb, RgbImage, Rgba,
    RgbaImage, imageops,
};
use moxcms::{ColorProfile, Layout, TransformOptions};
use serde::Deserialize;
use tiff::encoder::{TiffEncoder, colortype};

use crate::download::{digest, download};
use crate::{cuts, fetch_native, folders, info, pictures, songs, tracks, videos};

/// Change it when this file makes other samples, so that the old ones are made again.
const VERSION: u32 = 20;
/// More than any sample needs.
const DOWNLOAD_BYTES: u64 = 32 << 20;

#[derive(Deserialize)]
struct Manifest {
    file: Vec<Sample>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    /// Where it goes in `target/fixtures`.
    name: String,
    url: String,
    sha256: String,
    /// For people: nothing here depends on it.
    #[serde(rename = "licence")]
    _licence: String,
}

pub fn folder() -> PathBuf {
    crate::root().join("target").join("fixtures")
}

/// Makes the samples, unless they are already there.
pub fn run() -> anyhow::Result<()> {
    // The videos are made with FFmpeg, and the tests play them with libmpv.
    fetch_native::run()?;
    let folder = folder();
    let manifest = fs::read_to_string(crate::root().join("fixtures/manifest.toml"))
        .context("fixtures/manifest.toml")?;
    let stamp = folder.join("made.txt");
    let made = format!("{VERSION} {}", digest(manifest.as_bytes())?);
    if fs::read_to_string(&stamp).is_ok_and(|text| text == made) {
        println!("The sample files are already in {}", folder.display());
        return Ok(());
    }

    let images = folder.join("image");
    fs::create_dir_all(&images)?;
    fs::create_dir_all(folder.join("reference"))?;
    println!("Making the sample files…");
    make_images(&images)?;
    videos::make(&folder.join("video"), &images.join("sample.png"))?;
    cuts::make(&folder.join("video"), &images.join("sample.png"))?;
    tracks::make(&folder.join("tracks"), &images.join("sample.png"))?;
    let manifest: Manifest = toml::from_str(&manifest).context("fixtures/manifest.toml")?;
    for sample in &manifest.file {
        println!("Downloading {}…", sample.name);
        fetch(sample, &folder).with_context(|| sample.url.clone())?;
    }
    songs::make(&folder)?;
    // The tests also play the long song of `bench audio`.
    songs::measured(&folder.join("bench"))?;
    info::make(&folder.join("info"))?;
    info::plate(&images.join("plate.jpg"))?;
    println!("Making the folders…");
    folders::make(&folder)?;
    fs::write(stamp, made)?;
    println!("The sample files are in {}", folder.display());
    Ok(())
}

fn fetch(sample: &Sample, folder: &Path) -> anyhow::Result<()> {
    let is_plain = |part: &str| !part.is_empty() && part != ".." && !part.contains([':', '\\']);
    ensure!(
        sample.name.split('/').all(is_plain),
        "a sample can only go in target/fixtures"
    );
    download(
        &sample.url,
        &sample.sha256,
        DOWNLOAD_BYTES,
        &folder.join(&sample.name),
    )
}

fn make_images(folder: &Path) -> anyhow::Result<()> {
    let card = card(640, 400);
    let rgb = DynamicImage::from(card.clone());

    // One of each format, all with the same picture. The PNG is the reference of the others.
    rgb.save_with_format(folder.join("sample.png"), ImageFormat::Png)?;
    rgb.save_with_format(folder.join("sample.bmp"), ImageFormat::Bmp)?;
    rgb.save_with_format(folder.join("sample.webp"), ImageFormat::WebP)?;
    rgb.save_with_format(folder.join("sample.tif"), ImageFormat::Tiff)?;
    let jpeg = jpeg(&card, None, None)?;
    fs::write(folder.join("sample.jpg"), &jpeg)?;
    animation(&folder.join("sample.gif"), std::slice::from_ref(&card), 100)?;
    let frames: Vec<_> = (0..6).map(moving_dot).collect();
    animation(&folder.join("animated.gif"), &frames, 100)?;
    appearing(&folder.join("appears.gif"), &card)?;
    videos::ffmpeg(
        "",
        &[&folder.join("animated.gif")],
        "-plays 0 -f apng",
        &folder.join("animated.png"),
    )?;
    // The dot comes and goes 50 times.
    let frames: Vec<_> = (0..500).map(|step| frames[step % 10 % 6].clone()).collect();
    animation(&folder.join("many-frames.gif"), &frames, 40)?;
    icon(&folder.join("sample.ico"), &card)?;
    icons_with_other_png(folder, &card)?;
    pages(&folder.join("pages.tif"), &card)?;

    chart(1200, 900).save(folder.join("chart.png"))?;
    transparent(640, 400).save(folder.join("transparent.png"))?;
    DynamicImage::from(rgb.to_rgb16()).save(folder.join("deep.png"))?;
    // Lies down in the file and says that it must be turned.
    let lying = imageops::rotate270(&card);
    fs::write(
        folder.join("rotated-exif.jpg"),
        self::jpeg(&lying, Some(exif_orientation(6)), None)?,
    )?;
    let in_adobe_rgb = in_adobe_rgb(&card)?;
    fs::write(
        folder.join("profile-adobe-rgb.jpg"),
        self::jpeg(
            &in_adobe_rgb,
            None,
            Some(ColorProfile::new_adobe_rgb().encode()?),
        )?,
    )?;
    pictures::make(
        folder,
        &pictures::Originals {
            card: &card,
            in_adobe_rgb: &in_adobe_rgb,
            transparent: &transparent(640, 400),
            lying_jpeg: &self::jpeg(&lying, None, None)?,
        },
    )?;
    fs::write(
        folder.join("photo-12mp.jpg"),
        self::jpeg(&photo(4000, 3000), None, None)?,
    )?;

    // Those that are not what they seem.
    fs::copy(folder.join("sample.png"), folder.join("png-named.jpg"))?;
    fs::write(folder.join("truncated.jpg"), &jpeg[..jpeg.len() / 2])?;
    fs::write(folder.join("empty.jpg"), [])?;
    fs::write(
        folder.join("not-an-image.jpg"),
        "This is a text with the name of a picture.\r\n",
    )?;
    fs::write(folder.join("too-large.png"), png_header(65_535, 65_535))?;
    Ok(())
}

/// A picture in which any turn, cut or change of colour shows: each corner has its own colour.
pub fn card(width: u32, height: u32) -> RgbImage {
    let corner = width.min(height) / 5;
    RgbImage::from_fn(width, height, |x, y| {
        let (left, right) = (x < corner, x >= width - corner);
        let (top, bottom) = (y < corner, y >= height - corner);
        Rgb(match (left, right, top, bottom) {
            (true, _, true, _) => [220, 40, 40],
            (_, true, true, _) => [40, 170, 70],
            (true, _, _, true) => [50, 80, 210],
            (_, true, _, true) => [245, 245, 245],
            _ => {
                let across = (x * 160 / width) as u8;
                let down = (y * 120 / height) as u8;
                [60 + across, 120, 180 - down]
            }
        })
    })
}

/// The card with a line every 100 pixels, so that an angle shows too.
fn chart(width: u32, height: u32) -> RgbImage {
    let mut chart = card(width, height);
    for (x, y, pixel) in chart.enumerate_pixels_mut() {
        if x % 100 == 0 || y % 100 == 0 {
            *pixel = Rgb([20, 20, 20]);
        }
    }
    chart
}

/// A disc that fades towards its edge, on nothing.
fn transparent(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let distance = (x as f32 - width as f32 / 2.0).hypot(y as f32 - height as f32 / 2.0);
        let radius = height as f32 * 0.45;
        let alpha = ((1.0 - distance / radius) * 2.0).clamp(0.0, 1.0);
        Rgba([240, 120, 30, (alpha * 255.0) as u8])
    })
}

fn moving_dot(step: u32) -> RgbImage {
    RgbImage::from_fn(160, 100, |x, y| {
        if x.abs_diff(20 + step * 24).pow(2) + y.abs_diff(50).pow(2) < 144 {
            Rgb([230, 60, 60])
        } else {
            Rgb([30, 40, 60])
        }
    })
}

/// Soft shapes with fine grain, so that it takes as long to read as a real photograph.
pub fn photo(width: u32, height: u32) -> RgbImage {
    let mut random = 0x2545_F491_u32;
    RgbImage::from_fn(width, height, |x, y| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        let grain = (random % 17) as f32 - 8.0;
        let (across, down) = (x as f32 / width as f32, y as f32 / height as f32);
        let wave = |a: f32, b: f32, phase: f32| ((across * a + down * b) * TAU + phase).sin();
        let light =
            128.0 + 60.0 * wave(1.3, 0.8, 0.0) + 25.0 * wave(9.0, 14.0, wave(3.0, 2.0, 1.0));
        let detail = 12.0 * wave(160.0, 90.0, 4.0 * wave(5.0, 3.0, 0.0));
        let shade = |shift: f32| (light + detail + grain + shift).clamp(0.0, 255.0) as u8;
        Rgb([
            shade(20.0 * wave(0.7, 0.2, 0.5)),
            shade(0.0),
            shade(30.0 * wave(0.2, 0.9, 2.0)),
        ])
    })
}

pub fn jpeg(
    picture: &RgbImage,
    exif: Option<Vec<u8>>,
    profile: Option<Vec<u8>>,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 92);
    if let Some(exif) = exif {
        encoder.set_exif_metadata(exif)?;
    }
    if let Some(profile) = profile {
        encoder.set_icc_profile(profile)?;
    }
    encoder.write_image(
        picture,
        picture.width(),
        picture.height(),
        ExtendedColorType::Rgb8,
    )?;
    Ok(bytes)
}

/// A block of EXIF that says only how the picture must be turned.
fn exif_orientation(orientation: u8) -> Vec<u8> {
    let mut exif = b"MM\0\x2A\0\0\0\x08".to_vec();
    exif.extend([0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
    exif.extend([0; 4]);
    exif
}

/// The same colours, with the numbers they have in Adobe RGB.
fn in_adobe_rgb(picture: &RgbImage) -> anyhow::Result<RgbImage> {
    let transform = ColorProfile::new_srgb().create_transform_8bit(
        Layout::Rgb,
        &ColorProfile::new_adobe_rgb(),
        Layout::Rgb,
        TransformOptions::default(),
    )?;
    let mut converted = picture.clone();
    transform.transform(picture, &mut converted)?;
    Ok(converted)
}

/// An animation whose first picture covers everything and whose second one has a hole.
fn appearing(path: &Path, card: &RgbImage) -> anyhow::Result<()> {
    let whole = DynamicImage::from(card.clone()).to_rgba8();
    let mut holed = whole.clone();
    for (x, _, pixel) in holed.enumerate_pixels_mut() {
        if x < 200 {
            *pixel = Rgba([0; 4]);
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes);
    encoder.set_repeat(Repeat::Infinite)?;
    for frame in [whole, holed] {
        let delay = Delay::from_numer_denom_ms(400, 1);
        encoder.encode_frame(Frame::from_parts(frame, 0, 0, delay))?;
    }
    drop(encoder);
    // The encoder leaves each picture under the next one. This says that it is taken away.
    let marks: Vec<_> = (0..bytes.len() - 8)
        .filter(|at| bytes[*at..].starts_with(b"\x21\xF9\x04") && bytes[at + 7] == 0)
        .collect();
    ensure!(marks.len() == 2, "the marks of the pictures are not clear");
    for at in marks {
        bytes[at + 3] = bytes[at + 3] & !0x1C | 2 << 2;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn animation(path: &Path, frames: &[RgbImage], delay_ms: u32) -> anyhow::Result<()> {
    let mut encoder = GifEncoder::new(BufWriter::new(File::create(path)?));
    encoder.set_repeat(Repeat::Infinite)?;
    for frame in frames {
        let frame = DynamicImage::from(frame.clone()).to_rgba8();
        let delay = Delay::from_numer_denom_ms(delay_ms, 1);
        encoder.encode_frame(Frame::from_parts(frame, 0, 0, delay))?;
    }
    Ok(())
}

fn icon(path: &Path, picture: &RgbImage) -> anyhow::Result<()> {
    let frames = [16, 256, 48]
        .map(|side| {
            let picture = imageops::resize(picture, side, side, imageops::FilterType::Triangle);
            let picture = DynamicImage::from(picture).to_rgba8();
            IcoFrame::as_png(&picture, side, side, ExtendedColorType::Rgba8)
        })
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    IcoEncoder::new(File::create(path)?).encode_images(&frames)?;
    Ok(())
}

/// Icons whose picture is a PNG without transparency. The size of the second one is not that of its entry.
/// The same pictures alone are their references.
fn icons_with_other_png(folder: &Path, picture: &RgbImage) -> anyhow::Result<()> {
    let square = imageops::resize(picture, 256, 256, imageops::FilterType::Triangle);
    let gray = imageops::resize(picture, 300, 200, imageops::FilterType::Triangle);
    for (name, picture) in [
        ("rgb-png.ico", DynamicImage::from(square)),
        (
            "gray-png.ico",
            DynamicImage::from(DynamicImage::from(gray).to_luma16()),
        ),
    ] {
        let mut png = Vec::new();
        picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
        fs::write(
            folder
                .with_file_name("reference")
                .join(format!("{name}.png")),
            &png,
        )?;
        let frame = IcoFrame::with_encoded(png, 256, 256, ExtendedColorType::Rgb8)?;
        IcoEncoder::new(File::create(folder.join(name))?).encode_images(&[frame])?;
    }
    Ok(())
}

fn pages(path: &Path, first: &RgbImage) -> anyhow::Result<()> {
    let mut encoder = TiffEncoder::new(BufWriter::new(File::create(path)?))?;
    for page in [first, &moving_dot(0), &moving_dot(3)] {
        encoder.write_image::<colortype::RGB8>(page.width(), page.height(), page)?;
    }
    Ok(())
}

/// The beginning of a PNG of that size, without its pixels.
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut header = b"IHDR".to_vec();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 8 bits, red, green, blue and alpha.
    header.extend([8, 6, 0, 0, 0]);
    let mut file = b"\x89PNG\r\n\x1A\n".to_vec();
    for chunk in [&header[..], b"IDAT", b"IEND"] {
        file.extend((chunk.len() as u32 - 4).to_be_bytes());
        file.extend(chunk);
        file.extend(crc32(chunk).to_be_bytes());
    }
    file
}

pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
        })
    })
}
