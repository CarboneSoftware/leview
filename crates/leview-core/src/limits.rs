//! The largest things Leview accepts, so that a file cannot ask for all the memory.

use crate::{Error, ErrorKind};

/// Size of an image file.
pub const IMAGE_FILE_BYTES: u64 = 1 << 30;
/// Pixels on each side of an image.
pub const IMAGE_SIDE: u32 = 65_535;
/// Pixels of an image.
pub const IMAGE_PIXELS: u64 = 1 << 28;
/// Memory of an image worker.
pub const IMAGE_WORKER_BYTES: usize = 3 << 30;
/// Memory of an export worker, besides the picture that it is lent.
pub const EXPORT_WORKER_BYTES: usize = 3 << 30;
/// Memory of a media worker. mpv keeps up to 150 MB of the file ahead, and an 8K video needs large frames.
pub const MEDIA_WORKER_BYTES: usize = 4 << 30;
/// Memory of a print worker, besides the picture that it is lent. The program of the maker of the printer is in it.
pub const PRINT_WORKER_BYTES: usize = 3 << 30;
/// Memory of FFmpeg while it saves. Compressing an 8K video with 10 bits takes most of it.
pub const FFMPEG_BYTES: usize = 8 << 30;
/// Tracks of a video or a song, and letters of their titles: more than any real file has.
pub const TRACKS: usize = 256;
pub const TRACK_LETTERS: usize = 200;
/// The cover of a song that is written as a text of its tags, which FFmpeg has whole in memory several times.
pub const COVER_BYTES: u64 = 64 << 20;
/// A message between processes, with its end of line.
pub const MESSAGE_BYTES: usize = 1 << 20;

/// Refuses a file that is too large to read.
pub fn check_file_size(bytes: u64) -> Result<(), Error> {
    if bytes > IMAGE_FILE_BYTES {
        return Err(Error::new(ErrorKind::TooLarge, format!("{bytes} bytes")));
    }
    Ok(())
}

/// Refuses the size that a file says its picture has, before any memory is reserved for it.
pub fn check_image_size(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::new(ErrorKind::Damaged, "it has no pixels"));
    }
    if width.max(height) > IMAGE_SIDE || u64::from(width) * u64::from(height) > IMAGE_PIXELS {
        return Err(Error::new(
            ErrorKind::TooLarge,
            format!("{width} x {height} pixels"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(width: u32, height: u32) -> Option<ErrorKind> {
        check_image_size(width, height)
            .err()
            .map(|error| error.kind)
    }

    #[test]
    fn sizes_up_to_the_limit_are_accepted() {
        assert_eq!(refused(1, 1), None);
        assert_eq!(refused(16_384, 16_384), None);
        assert_eq!(refused(65_535, 4_000), None);
    }

    #[test]
    fn larger_and_empty_ones_are_not() {
        assert_eq!(refused(65_536, 1), Some(ErrorKind::TooLarge));
        assert_eq!(refused(16_385, 16_384), Some(ErrorKind::TooLarge));
        assert_eq!(refused(u32::MAX, u32::MAX), Some(ErrorKind::TooLarge));
        assert_eq!(refused(0, 10), Some(ErrorKind::Damaged));
        assert!(check_file_size(IMAGE_FILE_BYTES).is_ok());
        assert!(check_file_size(IMAGE_FILE_BYTES + 1).is_err());
    }
}
