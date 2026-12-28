//! The rules of saving an image (FR-18): the name that is suggested, those that Windows does not allow, when the original
//! can be replaced and what the user has to know before saving.

use serde::{Deserialize, Serialize};

use crate::formats::{FORMATS, FormatId, FormatInfo};
use crate::ipc::{Attached, ExportMetadata, ImageInfo, Unseen};
use crate::limits::{IMAGE_PIXELS, IMAGE_SIDE};
use crate::picture::Size;

/// The formats in which an image can be saved, in the order in which they are offered.
pub const OUTPUTS: [FormatId; 5] = [
    FormatId::Jpeg,
    FormatId::Png,
    FormatId::Webp,
    FormatId::Tiff,
    FormatId::Bmp,
];

/// The first quality, from 1 to [`BEST_QUALITY`].
pub const QUALITY: u8 = 90;
pub const BEST_QUALITY: u8 = 100;

/// Bits of each channel in what is saved.
const SAVED_BITS: u8 = 8;
/// The longest name of a file, in UTF-16 units.
const NAME_UNITS: usize = 255;
/// The longest XMP that fits in a JPEG, which has it in one part.
pub const JPEG_XMP_BYTES: usize = 65_504;
/// Pixels on each side of a WebP.
const WEBP_SIDE: u32 = 16_383;

/// How an image is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOptions {
    /// One of [`OUTPUTS`].
    pub format: FormatId,
    /// Only for the formats that have it.
    pub quality: u8,
    pub width: u32,
    pub height: u32,
}

impl ExportOptions {
    pub fn size(&self) -> Size {
        [self.width, self.height]
    }
}

/// What is known of a format. All of them are in the table.
pub fn info_of(format: FormatId) -> &'static FormatInfo {
    FORMATS
        .iter()
        .find(|info| info.id == format)
        .unwrap_or(&FORMATS[0])
}

/// Whether the user chooses between quality and size.
pub fn has_quality(format: FormatId) -> bool {
    matches!(format, FormatId::Jpeg | FormatId::Webp)
}

pub fn has_transparency(format: FormatId) -> bool {
    !matches!(format, FormatId::Jpeg | FormatId::Bmp)
}

/// The most pixels that each side can have.
pub fn longest_side(format: FormatId) -> u32 {
    match format {
        FormatId::Webp => WEBP_SIDE,
        _ => IMAGE_SIDE,
    }
}

/// Whether a picture of this size can be saved in a format.
pub fn fits(format: FormatId, [width, height]: Size) -> bool {
    let is_side = |side: u32| (1..=longest_side(format)).contains(&side);
    is_side(width) && is_side(height) && u64::from(width) * u64::from(height) <= IMAGE_PIXELS
}

/// The format that is chosen at first: that of the original or, if it cannot be written, one that loses nothing that
/// is seen.
pub fn first_format(original: FormatId, has_alpha: bool) -> FormatId {
    if OUTPUTS.contains(&original) {
        original
    } else if has_alpha {
        FormatId::Png
    } else {
        FormatId::Jpeg
    }
}

/// The extension of the copy, without the dot. That of the original stays if it is one of the format.
pub fn extension(format: FormatId, original: &str) -> &str {
    let known = info_of(format).extensions;
    if known.iter().any(|one| one.eq_ignore_ascii_case(original)) {
        original
    } else {
        known.first().copied().unwrap_or_default()
    }
}

/// How a copy differs from its original, which its name says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difference {
    Edited,
    /// Its new width.
    Resized(u32),
    /// It is only another file, perhaps in another format.
    Nothing,
}

impl Difference {
    pub fn new(is_edited: bool, original: Size, saved: Size) -> Self {
        if is_edited {
            Self::Edited
        } else if original != saved {
            Self::Resized(saved[0])
        } else {
            Self::Nothing
        }
    }
}

/// `IMG_2043 (edited)`: the name of the original with a mark, which is cut if there is no room for both.
pub fn suggested_name(original: &str, mark: &str, extension: &str) -> String {
    let end = format!(" ({mark})");
    let units = |text: &str| text.encode_utf16().count();
    let room = NAME_UNITS.saturating_sub(units(&end) + units(extension) + 1);
    let mut used = 0;
    let start: String = original
        .chars()
        .take_while(|letter| {
            used += letter.len_utf16();
            used <= room
        })
        .collect();
    format!("{}{end}", start.trim_end())
}

/// `Bay crossing 4.00`: the name of a frame of a video, without its extension, from that of the video and the time as it is
/// written. It leaves room for the number of [`numbered`].
pub fn frame_name(video: &str, time: &str) -> String {
    const ROOM: usize = 200;
    let mut used = 0;
    let start: String = video
        .chars()
        .take_while(|letter| {
            used += letter.len_utf16();
            used <= ROOM
        })
        .collect();
    // Windows does not let a name have colons.
    format!("{} {}", start.trim_end(), time.replace(':', "."))
}

/// The name of the file number `number` of those that would have the same one: `a`, `a (2)`, `a (3)`...
pub fn numbered(name: &str, number: u32) -> String {
    if number <= 1 {
        name.to_owned()
    } else {
        format!("{name} ({number})")
    }
}

/// Why a file cannot have a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    /// It has a letter that Windows keeps for itself.
    Letter,
    /// Windows gives that name to a device.
    Device,
    TooLong,
}

/// Checks a name without its extension.
pub fn check_name(name: &str, extension: &str) -> Result<(), NameError> {
    if name.trim().is_empty() {
        return Err(NameError::Empty);
    }
    let is_kept = |letter: char| {
        letter.is_control()
            || matches!(letter, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    };
    if name.contains(is_kept) {
        return Err(NameError::Letter);
    }
    // Also with anything after a dot, and with spaces before it.
    let first = name.split('.').next().unwrap_or_default().trim();
    if is_device(first) {
        return Err(NameError::Device);
    }
    if name.encode_utf16().count() + 1 + extension.encode_utf16().count() > NAME_UNITS {
        return Err(NameError::TooLong);
    }
    Ok(())
}

fn is_device(name: &str) -> bool {
    let name = name.to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&name.as_str()) {
        return true;
    }
    let port = name
        .strip_prefix("COM")
        .or_else(|| name.strip_prefix("LPT"));
    port.is_some_and(|number| {
        let mut letters = number.chars();
        let is_number = |letter: char| letter.is_ascii_digit() || matches!(letter, '¹' | '²' | '³');
        letters.next().is_some_and(is_number) && letters.next().is_none()
    })
}

/// Why the original cannot be replaced (BR-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoReplacement {
    /// Leview does not write its format.
    Format(FormatId),
    /// It would lose the pages that are not seen.
    Pages,
    /// It would lose the movement.
    Animation,
    /// It would lose something else that is not seen.
    Unseen(Unseen),
    /// The user has chosen another format than that of the original, which keeps its name.
    OtherFormat(FormatId),
}

/// Whether the original can be replaced with a picture in the format `chosen`.
pub fn check_replacement(original: &ImageInfo, chosen: FormatId) -> Result<(), NoReplacement> {
    if !OUTPUTS.contains(&original.format) {
        Err(NoReplacement::Format(original.format))
    } else if original.animated {
        Err(NoReplacement::Animation)
    } else if original.pages > 1 {
        Err(NoReplacement::Pages)
    } else if let Some(unseen) = original.unseen.first() {
        Err(NoReplacement::Unseen(*unseen))
    } else if original.format != chosen {
        Err(NoReplacement::OtherFormat(original.format))
    } else {
        Ok(())
    }
}

/// What will not be in the saved file as it is in the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Only the frame that is shown is saved.
    OneFrame,
    /// Only the page that is shown is saved.
    OnePage,
    /// The format has no transparency, so it becomes white.
    White(FormatId),
    /// The original has this many bits per channel, and the copy 8.
    FewerBits(u8),
    /// Its sides have another proportion.
    Stretched,
    /// The original has this besides its picture.
    Without(Attached),
    /// The format keeps nothing of what the original says about itself.
    NoMetadata(FormatId),
    /// A part of it is too long to be kept.
    LessMetadata,
}

/// `has_alpha` is whether something can be seen through the picture that is saved, which may not be the first one of
/// its file. `size` is that of the picture before it is saved, which may have been cut since it was opened.
pub fn notices(
    original: &ImageInfo,
    has_alpha: bool,
    size: Size,
    metadata: &ExportMetadata,
    options: &ExportOptions,
) -> Vec<Notice> {
    let mut notices = Vec::new();
    if original.animated {
        notices.push(Notice::OneFrame);
    } else if original.pages > 1 {
        notices.push(Notice::OnePage);
    }
    if has_alpha && !has_transparency(options.format) {
        notices.push(Notice::White(options.format));
    }
    notices.extend(original.attached.iter().map(|lost| Notice::Without(*lost)));
    if original.bit_depth > SAVED_BITS {
        notices.push(Notice::FewerBits(original.bit_depth));
    }
    if is_stretched(size, options.size()) {
        notices.push(Notice::Stretched);
    }
    let is_long = options.format == FormatId::Jpeg && metadata.xmp.len() > JPEG_XMP_BYTES;
    if options.format == FormatId::Bmp && !metadata.is_empty() {
        notices.push(Notice::NoMetadata(options.format));
    } else if metadata.is_partial || is_long {
        notices.push(Notice::LessMetadata);
    }
    notices
}

/// Whether neither side is the one that goes with the other. Each one is a whole number of pixels, so the proportion is
/// never exact.
fn is_stretched(original: Size, [width, height]: Size) -> bool {
    follow(original[0], original[1], width) != height
        && follow(original[1], original[0], height) != width
}

/// The other side of a picture of `side` by `other` once `side` is `new`.
fn follow(side: u32, other: u32, new: u32) -> u32 {
    let side = u64::from(side.max(1));
    let follows = (u64::from(other) * u64::from(new) + side / 2) / side;
    follows.clamp(1, u32::MAX.into()) as u32
}

/// The size with which an image is saved, as the user writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sides {
    original: Size,
    /// Nothing while the user has written no number.
    width: Option<u32>,
    height: Option<u32>,
    is_locked: bool,
}

impl Sides {
    /// Those of the picture, with its proportion locked.
    pub fn new(original: Size) -> Self {
        Self {
            original,
            width: Some(original[0]),
            height: Some(original[1]),
            is_locked: true,
        }
    }

    pub fn original(&self) -> Size {
        self.original
    }

    pub fn width(&self) -> Option<u32> {
        self.width
    }

    pub fn height(&self) -> Option<u32> {
        self.height
    }

    pub fn is_locked(&self) -> bool {
        self.is_locked
    }

    pub fn size(&self) -> Option<Size> {
        Some([self.width?, self.height?])
    }

    pub fn set_width(&mut self, width: Option<u32>) {
        self.width = width;
        if self.is_locked {
            self.height = width.map(|width| follow(self.original[0], self.original[1], width));
        }
    }

    pub fn set_height(&mut self, height: Option<u32>) {
        self.height = height;
        if self.is_locked {
            self.width = height.map(|height| follow(self.original[1], self.original[0], height));
        }
    }

    /// When it is locked again, the height follows the width.
    pub fn lock(&mut self, is_locked: bool) {
        self.is_locked = is_locked;
        if self.width.is_some() {
            self.set_width(self.width);
        } else {
            self.set_height(self.height);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::Family;

    fn image(format: FormatId) -> ImageInfo {
        ImageInfo {
            format,
            width: 4032,
            height: 3024,
            bit_depth: 8,
            pixel_bits: 24,
            has_alpha: false,
            pages: 1,
            animated: false,
            unseen: Vec::new(),
            attached: Vec::new(),
            density: None,
            rendered: [1008, 756],
        }
    }

    fn options(format: FormatId, [width, height]: Size) -> ExportOptions {
        ExportOptions {
            format,
            quality: QUALITY,
            width,
            height,
        }
    }

    #[test]
    fn the_outputs_are_the_images_that_can_be_written() {
        let mut writable: Vec<_> = FORMATS
            .iter()
            .filter(|info| info.family == Family::Image && info.writable)
            .map(|info| info.id)
            .collect();
        writable.sort_by_key(|id| OUTPUTS.iter().position(|output| output == id));
        assert_eq!(writable, OUTPUTS);
        assert!(OUTPUTS.iter().all(|output| info_of(*output).id == *output));
    }

    #[test]
    fn a_copy_never_has_the_name_of_its_original() {
        for (difference, mark) in [
            (Difference::new(true, [4, 3], [2, 1]), "edited"),
            (Difference::new(false, [4032, 3024], [1600, 1200]), "1600"),
            (Difference::new(false, [4, 3], [4, 3]), "copy"),
        ] {
            let expected = match difference {
                Difference::Edited => "edited".to_owned(),
                Difference::Resized(width) => width.to_string(),
                Difference::Nothing => "copy".to_owned(),
            };
            assert_eq!(expected, mark);
            let name = suggested_name("IMG_2043", mark, "jpg");
            assert_eq!(name, format!("IMG_2043 ({mark})"));
        }
        // One without room for more letters.
        for long in ["ñ".repeat(251), "🙂".repeat(125)] {
            let name = suggested_name(&long, "edited", "jpeg");
            assert!(name.ends_with(" (edited)"));
            assert_eq!(check_name(&name, "jpeg"), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_frame_has_the_name_of_its_video_and_its_time() {
        assert_eq!(frame_name("Bay crossing", "4:00"), "Bay crossing 4.00");
        assert_eq!(frame_name("Film", "1:02:03"), "Film 1.02.03");
        let long = numbered(&frame_name(&"ñ".repeat(255), "10:02:03"), 9_999);
        assert!(long.ends_with(" 10.02.03 (9999)"));
        assert_eq!(check_name(&long, "png"), Ok(()));
        let names = [1, 2, 3].map(|number| numbered("a", number));
        assert_eq!(names, ["a", "a (2)", "a (3)"]);
    }

    #[test]
    fn names_that_windows_does_not_allow_say_why() {
        for (name, error) in [
            ("", NameError::Empty),
            ("  ", NameError::Empty),
            ("Lake 7:30?", NameError::Letter),
            (r"a\b", NameError::Letter),
            ("a\tb", NameError::Letter),
            ("nul", NameError::Device),
            ("Con.old", NameError::Device),
            ("COM7", NameError::Device),
            ("lpt² ", NameError::Device),
        ] {
            assert_eq!(check_name(name, "jpg"), Err(error), "{name:?}");
        }
        assert_eq!(check_name(&"a".repeat(252), "jpg"), Err(NameError::TooLong));
        assert_eq!(check_name(&"a".repeat(251), "jpg"), Ok(()));
        for name in [
            "Año 日本",
            "a.b",
            ".a",
            "COM",
            "COM10",
            "console",
            "a%b & c'd",
        ] {
            assert_eq!(check_name(name, "jpg"), Ok(()), "{name}");
        }
    }

    #[test]
    fn the_extension_of_the_original_stays_if_it_is_of_the_format() {
        assert_eq!(extension(FormatId::Jpeg, "JPEG"), "JPEG");
        assert_eq!(extension(FormatId::Jpeg, "png"), "jpg");
        assert_eq!(extension(FormatId::Tiff, "heic"), "tif");
        assert_eq!(extension(FormatId::Webp, ""), "webp");
    }

    #[test]
    fn the_first_format_loses_nothing_that_is_seen() {
        assert_eq!(first_format(FormatId::Tiff, false), FormatId::Tiff);
        assert_eq!(first_format(FormatId::Webp, true), FormatId::Webp);
        assert_eq!(first_format(FormatId::Heic, false), FormatId::Jpeg);
        assert_eq!(first_format(FormatId::Gif, true), FormatId::Png);
    }

    #[test]
    fn an_original_with_more_than_what_is_seen_is_not_replaced() {
        for output in OUTPUTS {
            assert_eq!(check_replacement(&image(output), output), Ok(()));
        }
        for format in [FormatId::Heic, FormatId::Raw, FormatId::Svg, FormatId::Gif] {
            assert_eq!(
                check_replacement(&image(format), FormatId::Jpeg),
                Err(NoReplacement::Format(format))
            );
        }
        let pages = ImageInfo {
            pages: 3,
            ..image(FormatId::Tiff)
        };
        assert_eq!(
            check_replacement(&pages, FormatId::Tiff),
            Err(NoReplacement::Pages)
        );
        let moving = ImageInfo {
            animated: true,
            ..image(FormatId::Webp)
        };
        assert_eq!(
            check_replacement(&moving, FormatId::Webp),
            Err(NoReplacement::Animation)
        );
        for unseen in [Unseen::Layers, Unseen::Channels, Unseen::Pictures] {
            let more = ImageInfo {
                unseen: vec![unseen],
                ..image(FormatId::Tiff)
            };
            assert_eq!(
                check_replacement(&more, FormatId::Tiff),
                Err(NoReplacement::Unseen(unseen))
            );
        }
        assert_eq!(
            check_replacement(&image(FormatId::Jpeg), FormatId::Png),
            Err(NoReplacement::OtherFormat(FormatId::Jpeg))
        );
    }

    #[test]
    fn what_is_lost_is_said_beforehand() {
        let size = [4032, 3024];
        let nothing = ExportMetadata::default();
        let said = |image: &ImageInfo, format, saved| {
            let options = options(format, saved);
            notices(image, image.has_alpha, size, &nothing, &options)
        };
        assert_eq!(said(&image(FormatId::Jpeg), FormatId::Bmp, size), []);
        let all = ImageInfo {
            has_alpha: true,
            bit_depth: 16,
            animated: true,
            pages: 1,
            ..image(FormatId::Png)
        };
        assert_eq!(
            said(&all, FormatId::Jpeg, [1600, 900]),
            [
                Notice::OneFrame,
                Notice::White(FormatId::Jpeg),
                Notice::FewerBits(16),
                Notice::Stretched
            ]
        );
        assert_eq!(
            said(&all, FormatId::Webp, size),
            [Notice::OneFrame, Notice::FewerBits(16)]
        );
        let pages = ImageInfo {
            pages: 2,
            ..image(FormatId::Tiff)
        };
        assert_eq!(said(&pages, FormatId::Tiff, size), [Notice::OnePage]);

        // The first picture of the file is not the one that is saved.
        let opaque = ImageInfo {
            animated: true,
            ..image(FormatId::Gif)
        };
        assert_eq!(
            notices(&opaque, true, size, &nothing, &options(FormatId::Bmp, size)),
            [Notice::OneFrame, Notice::White(FormatId::Bmp)]
        );
    }

    /// The user decided it: it is said, and it does not stop anything.
    #[test]
    fn a_photo_with_a_video_or_more_light_can_be_replaced() {
        let photo = ImageInfo {
            attached: vec![Attached::Video, Attached::Hdr],
            ..image(FormatId::Jpeg)
        };
        assert_eq!(check_replacement(&photo, FormatId::Jpeg), Ok(()));
        let size = [4032, 3024];
        for format in [FormatId::Jpeg, FormatId::Png] {
            let options = options(format, size);
            assert_eq!(
                notices(&photo, false, size, &ExportMetadata::default(), &options),
                [
                    Notice::Without(Attached::Video),
                    Notice::Without(Attached::Hdr)
                ]
            );
        }
    }

    #[test]
    fn metadata_that_is_lost_is_said_beforehand() {
        let size = [4032, 3024];
        let said = |metadata: &ExportMetadata| {
            [FormatId::Jpeg, FormatId::Png, FormatId::Bmp].map(|format| {
                let image = image(FormatId::Jpeg);
                notices(&image, false, size, metadata, &options(format, size))
            })
        };
        let none: Vec<Notice> = Vec::new();
        let no_place = vec![Notice::NoMetadata(FormatId::Bmp)];
        assert_eq!(
            said(&ExportMetadata::default()),
            [(); 3].map(|()| none.clone())
        );
        let some = |bytes: usize, is_partial| ExportMetadata {
            xmp: vec![0; bytes],
            is_partial,
            ..ExportMetadata::default()
        };
        assert_eq!(
            said(&some(JPEG_XMP_BYTES, false)),
            [none.clone(), none.clone(), no_place.clone()]
        );
        let less = vec![Notice::LessMetadata];
        assert_eq!(
            said(&some(JPEG_XMP_BYTES + 1, false)),
            [less.clone(), none, no_place.clone()]
        );
        assert_eq!(said(&some(0, true)), [less.clone(), less, no_place]);
    }

    #[test]
    fn a_side_follows_the_other_while_the_proportion_is_locked() {
        let mut sides = Sides::new([4032, 3024]);
        sides.set_width(Some(1600));
        assert_eq!(sides.size(), Some([1600, 1200]));
        sides.set_height(Some(756));
        assert_eq!(sides.size(), Some([1008, 756]));
        sides.set_width(None);
        assert_eq!((sides.size(), sides.height()), (None, None));
        sides.set_width(Some(1));
        assert_eq!(sides.size(), Some([1, 1]));

        sides.lock(false);
        sides.set_width(Some(1600));
        sides.set_height(Some(900));
        assert_eq!(sides.size(), Some([1600, 900]));
        sides.lock(true);
        assert_eq!(sides.size(), Some([1600, 1200]));
        // A number that nobody can save does not overflow.
        sides.set_width(Some(u32::MAX));
        assert!(sides.size().is_some());
    }

    /// A whole number of pixels is never the exact proportion, whichever side the user writes.
    #[test]
    fn rounding_is_not_stretching() {
        let original = [4000, 2667];
        for side in 1..3000 {
            let mut sides = Sides::new(original);
            sides.set_width(Some(side));
            assert!(!is_stretched(original, sides.size().unwrap()), "{side}");
            sides.set_height(Some(side));
            assert!(!is_stretched(original, sides.size().unwrap()), "{side}");
        }
        assert!(is_stretched(original, [4000, 2600]));
    }

    #[test]
    fn a_picture_has_to_fit_in_its_format() {
        assert!(fits(FormatId::Jpeg, [65_535, 4_000]));
        assert!(!fits(FormatId::Jpeg, [65_536, 1]));
        assert!(!fits(FormatId::Png, [60_000, 60_000]));
        assert!(fits(FormatId::Webp, [16_383, 16_383]));
        assert!(!fits(FormatId::Webp, [16_384, 10]));
        assert!(!fits(FormatId::Tiff, [0, 10]));
    }
}
