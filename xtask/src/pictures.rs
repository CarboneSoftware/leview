//! The samples of HEIC, AVIF, SVG and the formats that are tried without a promise. They have the same picture as
//! the others, so that `sample.png` says how each one must look.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, anyhow, ensure};
use dds::header::Header;
use dds::{ColorFormat, Encoder, Format, ImageView, Size};
use image::{
    DynamicImage, GrayImage, ImageFormat, Luma, Rgb, Rgb32FImage, RgbImage, RgbaImage, imageops,
};
use moxcms::ColorProfile;
use zune_core::bit_depth::BitDepth;
use zune_core::colorspace::ColorSpace;
use zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

use crate::heif::{Codec, Coded, Heif};
use crate::videos::ffmpeg;

/// The pictures that all of them are made from.
pub struct Originals<'a> {
    pub card: &'a RgbImage,
    /// The same colours, with the numbers they have in Adobe RGB.
    pub in_adobe_rgb: &'a RgbImage,
    /// Something that can be seen through.
    pub transparent: &'a RgbaImage,
    /// The card as a JPEG that lies down.
    pub lying_jpeg: &'a [u8],
}

pub fn make(folder: &Path, from: &Originals) -> anyhow::Result<()> {
    let work = folder.with_file_name("work");
    fs::create_dir_all(&work)?;
    with_heif(folder, &work, from)?;
    fs::remove_dir_all(&work)?;

    let card = DynamicImage::from(from.card.clone());
    let clear = DynamicImage::from(from.transparent.clone());
    for (name, format) in [
        ("sample.tga", ImageFormat::Tga),
        ("sample.qoi", ImageFormat::Qoi),
        ("sample.ppm", ImageFormat::Pnm),
    ] {
        card.save_with_format(folder.join(name), format)?;
    }
    clear.save_with_format(folder.join("transparent.tga"), ImageFormat::Tga)?;
    clear.save_with_format(folder.join("transparent.qoi"), ImageFormat::Qoi)?;
    // Some programs leave the transparency of every pixel at zero.
    let mut forgotten = card.to_rgba8();
    forgotten.pixels_mut().for_each(|pixel| pixel[3] = 0);
    forgotten.save_with_format(folder.join("forgotten-alpha.tga"), ImageFormat::Tga)?;

    // These say the amount of light.
    let light = Rgb32FImage::from_fn(card.width(), card.height(), |x, y| {
        Rgb(from.card.get_pixel(x, y).0.map(light_of))
    });
    let light = DynamicImage::from(light);
    light.save_with_format(folder.join("sample.exr"), ImageFormat::OpenExr)?;
    light.save_with_format(folder.join("sample.hdr"), ImageFormat::Hdr)?;

    let png = folder.join("sample.png");
    let clear_png = folder.join("transparent.png");
    for (from, name, args) in [
        (&png, "sample.jp2", "-c:v libopenjpeg -pix_fmt rgb24"),
        (&png, "sample.j2k", "-c:v libopenjpeg -pix_fmt rgb24"),
        (&png, "deep.jp2", "-c:v libopenjpeg -pix_fmt rgb48le"),
        // Brightness and colour apart, with a quarter of the colour.
        (
            &png,
            "half-colour.jp2",
            "-vf scale=out_range=full:out_color_matrix=bt601,format=yuv420p -color_range pc -c:v libopenjpeg",
        ),
        (
            &clear_png,
            "transparent.jp2",
            "-c:v libopenjpeg -pix_fmt rgba",
        ),
        (&png, "run-length.tga", "-c:v targa -pix_fmt bgr24"),
        (&png, "sample.pgm", "-pix_fmt gray"),
        (&png, "sample.pbm", "-pix_fmt monob"),
        (&clear_png, "transparent.pam", "-pix_fmt rgba"),
        (&png, "deep.ppm", "-pix_fmt rgb48be"),
    ] {
        ffmpeg("", &[from], args, &folder.join(name))?;
    }

    for (name, format) in [
        ("sample.dds", Format::BC1_UNORM),
        ("smooth.dds", Format::BC7_UNORM),
        ("plain.dds", Format::B8G8R8A8_UNORM),
        ("light.dds", Format::R16G16B16A16_FLOAT),
    ] {
        let image = if format == Format::R16G16B16A16_FLOAT {
            &light
        } else {
            &card
        };
        texture(&folder.join(name), format, image)?;
    }
    texture(&folder.join("transparent.dds"), Format::BC3_UNORM, &clear)?;
    jpeg_xl(&folder.join("sample.jxl"), CARD, from.card, ColorSpace::RGB)?;
    jpeg_xl(
        &folder.join("transparent.jxl"),
        CARD,
        from.transparent,
        ColorSpace::RGBA,
    )?;
    // Leview accepts its size, but reading it takes more memory than a worker has for it.
    let [width, height] = [14_000, 10_000];
    jpeg_xl(
        &folder.join("large.jxl"),
        [width, height],
        &vec![90; width * height * 3],
        ColorSpace::RGB,
    )?;
    fs::write(folder.join("small.dng"), camera_file(from.lying_jpeg))?;

    fs::write(folder.join("sample.svg"), DRAWING)?;
    fs::write(folder.join("text.svg"), TEXT)?;
    fs::write(folder.join("outside.svg"), OUTSIDE)?;
    Ok(())
}

/// The size of the picture of most samples.
const CARD: [usize; 2] = [640, 400];

/// The amount of light of a sample of sRGB.
fn light_of(sample: u8) -> f32 {
    let value = f32::from(sample) / 255.0;
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// HEIC and AVIF in the ways in which phones and cameras write them.
fn with_heif(folder: &Path, work: &Path, from: &Originals) -> anyhow::Result<()> {
    let card = from.card;
    let lying = imageops::rotate270(card);
    let colours = DynamicImage::from(from.transparent.clone()).to_rgb8();
    let alpha = GrayImage::from_fn(card.width(), card.height(), |x, y| {
        Luma([from.transparent.get_pixel(x, y)[3]])
    });
    let alpha = DynamicImage::from(alpha).to_rgb8();
    let profile = ColorProfile::new_adobe_rgb().encode()?;
    // What does not fit in the last ones is cut.
    let tile = [352, 256];
    let mut wide = RgbImage::new(tile[0] * 2, tile[1] * 2);
    imageops::replace(&mut wide, card, 0, 0);
    let tiles = [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[column, row]| {
        let [left, top] = [column * tile[0], row * tile[1]];
        imageops::crop_imm(&wide, left, top, tile[0], tile[1]).to_image()
    });

    for (codec, extension) in [(Codec::Hevc, "heic"), (Codec::Av1, "avif")] {
        let code = |picture: &RgbImage, bits| code(work, picture, codec, bits);
        let write = |name: &str, file: &Heif| {
            fs::write(
                folder.join(format!("{name}.{extension}")),
                file.write(codec),
            )
        };
        write("sample", &Heif::of(code(card, 8)?))?;
        write("deep", &Heif::of(code(card, 10)?))?;
        // It says how and where it was taken.
        write(
            "details",
            &Heif {
                exif: Some(crate::info::photo_exif(-40.6512, -71.4087)),
                ..Heif::of(code(card, 8)?)
            },
        )?;
        // Lies down in the file. A quarter of a turn to the right makes it upright.
        write(
            "rotated",
            &Heif {
                quarters_left: 3,
                ..Heif::of(code(&lying, 8)?)
            },
        )?;
        write(
            "transparent",
            &Heif {
                alpha: Some(code(&alpha, 8)?),
                ..Heif::of(code(&colours, 8)?)
            },
        )?;
        write(
            "profile-adobe-rgb",
            &Heif {
                profile: Some(profile.clone()),
                ..Heif::of(code(from.in_adobe_rgb, 8)?)
            },
        )?;
        write(
            "tiles",
            &Heif {
                tiles: tiles
                    .iter()
                    .map(|tile| code(tile, 8))
                    .collect::<Result<_, _>>()?,
                size: [card.width(), card.height()],
                ..Heif::default()
            },
        )?;
    }
    Ok(())
}

/// One picture as FFmpeg compresses it, taken out of the video that it writes.
fn code(work: &Path, picture: &RgbImage, codec: Codec, bits: u8) -> anyhow::Result<Coded> {
    let from = work.join("from.png");
    let video = work.join("coded.mp4");
    picture.save(&from)?;
    let pixels = if bits == 8 { "yuv420p" } else { "yuv420p10le" };
    let encoder = match codec {
        Codec::Hevc => "libx265 -preset fast -crf 8 -tag:v hvc1 -x265-params log-level=error",
        Codec::Av1 => "libaom-av1 -crf 8 -cpu-used 6 -still-picture 1",
    };
    let args = format!(
        "-frames:v 1 -vf scale=out_range=full:out_color_matrix=bt601,format={pixels} -c:v {encoder}"
    );
    ffmpeg("", &[&from], &args, &video)?;
    let bytes = fs::read(&video)?;
    Coded::from_mp4(&bytes, codec, [picture.width(), picture.height()], bits)
        .context("the video has no picture")
}

fn texture(path: &Path, format: Format, picture: &DynamicImage) -> anyhow::Result<()> {
    let size = Size::new(picture.width(), picture.height());
    let header = Header::new_image(size.width, size.height, format);
    let mut encoder = Encoder::new(BufWriter::new(File::create(path)?), format, &header)?;
    let (pixels, color) = match picture {
        DynamicImage::ImageRgb32F(light) => {
            let bytes = light.as_raw().iter().flat_map(|value| value.to_ne_bytes());
            (bytes.collect(), ColorFormat::RGB_F32)
        }
        other => (other.to_rgba8().into_raw(), ColorFormat::RGBA_U8),
    };
    let view = ImageView::new(&pixels, size, color).context("another size")?;
    encoder.write_surface(view)?;
    encoder.finish()?;
    Ok(())
}

fn jpeg_xl(
    path: &Path,
    [width, height]: [usize; 2],
    pixels: &[u8],
    colours: ColorSpace,
) -> anyhow::Result<()> {
    let options = EncoderOptions::new(width, height, colours, BitDepth::Eight);
    let mut bytes = Vec::new();
    JxlSimpleEncoder::new(pixels, options)
        .encode(&mut bytes)
        .map_err(|error| anyhow!("{error:?}"))?;
    ensure!(!bytes.is_empty(), "nothing was written");
    fs::write(path, bytes)?;
    Ok(())
}

/// A file with the structure of those of a camera: what the sensor saw, which nobody shows, and a photo.
fn camera_file(photo: &[u8]) -> Vec<u8> {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    /// Where the second image starts, after the first one.
    const SECOND: u32 = 8 + 2 + 7 * 12 + 4;
    const DATA: u32 = SECOND + 2 + 6 * 12 + 4;
    const SENSOR: u32 = 64;
    let mut file = b"II\x2A\0\x08\0\0\0".to_vec();
    let mut image = |entries: &[(u16, u16, u32)]| {
        file.extend((entries.len() as u16).to_le_bytes());
        for (tag, kind, value) in entries {
            file.extend(tag.to_le_bytes());
            file.extend(kind.to_le_bytes());
            file.extend(1_u32.to_le_bytes());
            file.extend(value.to_le_bytes());
        }
        file.extend([0; 4]);
    };
    // What the sensor saw: a pattern of colours, 8 by 8 with 8 bits.
    image(&[
        (256, SHORT, 8),
        (257, SHORT, 8),
        (262, SHORT, 32_803),
        (273, LONG, DATA),
        (274, SHORT, 6),
        (279, LONG, SENSOR),
        (330, LONG, SECOND),
    ]);
    image(&[
        (254, LONG, 1),
        (259, SHORT, 7),
        (262, SHORT, 6),
        (273, LONG, DATA + SENSOR),
        (277, SHORT, 3),
        (279, LONG, photo.len() as u32),
    ]);
    file.extend([128; SENSOR as usize]);
    file.extend(photo);
    file
}

/// Its edges are at whole pixels, so that it can be checked at any size.
const DRAWING: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- Made by cargo xtask fixtures -->
<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 64 40">
  <rect width="16" height="16" fill="#dc2828"/>
  <rect x="48" width="16" height="16" fill="#28aa46"/>
  <rect y="24" width="16" height="16" fill="#3250d2"/>
  <circle cx="32" cy="20" r="8" fill="#f5f5f5" fill-opacity="0.5"/>
</svg>
"##;

const TEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="120">
  <rect width="320" height="120" fill="white"/>
  <text x="16" y="80" font-family="Segoe UI, Arial, sans-serif" font-size="64" fill="black">Leview</text>
</svg>
"##;

/// It asks for a picture of the web, for another of the disk and for a script. None of them can be seen.
const OUTSIDE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="320" height="200">
  <rect width="320" height="200" fill="#28aa46"/>
  <image x="0" y="0" width="160" height="200" href="http://127.0.0.1:9/picture.png"/>
  <image x="160" y="0" width="160" height="100" xlink:href="sample.png"/>
  <image x="160" y="100" width="160" height="100" href="file:///C:/Windows/Web/Wallpaper/Windows/img0.jpg"/>
  <script>document.documentElement.innerHTML = '&lt;rect width="320" height="200" fill="red"/&gt;';</script>
</svg>
"##;
