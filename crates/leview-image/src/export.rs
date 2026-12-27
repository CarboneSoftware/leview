//! The export worker: a process that writes one picture in one file, or says how large the file would be, and ends. It
//! gets the pixels, the metadata and the file from the UI process, and knows nothing else (architecture, section 5.3).

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{PixelType, ResizeOptions, Resizer};
use leview_core::ipc::{
    ExportCommand, ExportEvent, ExportMetadata, Exported, HandleValue, Outcome, Reply, Request,
    read_message, write_message,
};
use leview_core::limits::check_image_size;
use leview_core::picture::{self, Size};
use leview_core::save::ExportOptions;
use leview_core::{Error, ErrorKind, trace};
use leview_win::process;
use leview_win::shm::Lent;

use crate::encode::{Pixels, encode, reserve};
use crate::failure;

/// The part of the work that changing the size is.
const RESIZING: f32 = 0.2;

/// Does what it is asked for, once.
pub fn run() -> io::Result<()> {
    process::prepare_worker();
    let mut requests = BufReader::new(io::stdin().lock());
    let Some(Request { id, command }) = read_message(&mut requests)? else {
        return Ok(());
    };
    let ExportCommand::Export {
        pixels,
        size,
        options,
        metadata,
        file,
    } = command;
    let last = Cell::new(0);
    let tell = |done: f32| {
        let percent = (done * 100.0) as u8;
        if percent > last.replace(percent) {
            // If nobody listens, the UI process has ended and this one is about to.
            if let Err(error) = write_message(&mut io::stdout(), &ExportEvent::Progress { percent })
            {
                trace::failure("event_failed", &error);
            }
        }
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        export(pixels, size, &options, &metadata, file, &tell)
    }))
    .unwrap_or_else(|_| Err(failure(ErrorKind::Internal, "panic")));
    let outcome = Outcome::from(result.map(|bytes| Exported { bytes }));
    write_message(&mut io::stdout(), &Reply { id, outcome })
}

fn export(
    pixels: HandleValue,
    size: Size,
    options: &ExportOptions,
    metadata: &ExportMetadata,
    file: Option<HandleValue>,
    tell: &dyn Fn(f32),
) -> Result<u64, Error> {
    // First, so that it closes whatever happens.
    let file: Option<File> = file.map(process::receive_file).transpose()?;
    check_image_size(size[0], size[1])?;
    check_image_size(options.width, options.height)?;
    let lent = Lent::receive(pixels, picture::byte_length(size))?;
    let original = Pixels::new(size, lent.bytes())?;
    let (mut start, mut resized) = (0.0, Vec::new());
    let saved = if options.size() == size {
        original
    } else {
        resize(&original, lent.bytes(), size, options.size(), &mut resized)?;
        start = RESIZING;
        tell(start);
        Pixels::new(options.size(), &resized)?
    };
    let progress = |done: f32| tell(start + (1.0 - start) * done);
    match file {
        Some(file) => {
            let mut out = BufWriter::with_capacity(1 << 20, file);
            encode(
                &saved,
                options.format,
                options.quality,
                metadata,
                &mut out,
                &progress,
            )?;
            Ok(out.stream_position()?)
        }
        None => {
            let mut length = Length::default();
            encode(
                &saved,
                options.format,
                options.quality,
                metadata,
                &mut length,
                &progress,
            )?;
            Ok(length.whole)
        }
    }
}

/// Leaves in `resized` the picture with another size.
fn resize(
    original: &Pixels,
    bytes: &[u8],
    [width, height]: Size,
    new: Size,
    resized: &mut Vec<u8>,
) -> Result<(), Error> {
    let internal = |error: &dyn std::fmt::Display| failure(ErrorKind::Internal, error);
    let source =
        ImageRef::new(width, height, bytes, PixelType::U8x4).map_err(|error| internal(&error))?;
    let mut room = reserve(picture::byte_length(new))?;
    room.resize(picture::byte_length(new), 0);
    let mut drawn = Image::from_vec_u8(new[0], new[1], room, PixelType::U8x4)
        .map_err(|error| internal(&error))?;
    // The colour of a transparent pixel must not stain those next to it.
    let options = ResizeOptions::new().use_alpha(original.is_transparent());
    Resizer::new()
        .resize(&source, &mut drawn, &options)
        .map_err(|error| internal(&error))?;
    *resized = drawn.into_vec();
    Ok(())
}

/// Counts the bytes of a file that nobody writes.
#[derive(Default)]
struct Length {
    at: u64,
    whole: u64,
}

impl Write for Length {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.at += bytes.len() as u64;
        self.whole = self.whole.max(self.at);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Length {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::End(by) => self.whole.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = place.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transparent_colour_does_not_stain_the_others() {
        // White next to a red that cannot be seen.
        let bytes = [[255; 4], [0, 0, 255, 0]].concat().repeat(8);
        let original = Pixels::new([4, 4], &bytes).unwrap();
        let mut resized = Vec::new();
        resize(&original, &bytes, [4, 4], [1, 1], &mut resized).unwrap();
        assert!(resized[..3].iter().all(|value| *value > 250), "{resized:?}");
        assert!(resized[3].abs_diff(128) < 3);
    }

    #[test]
    fn the_length_is_that_of_the_whole_file() {
        let mut length = Length::default();
        length.write_all(&[0; 10]).unwrap();
        length.seek(SeekFrom::Start(4)).unwrap();
        length.write_all(&[0; 4]).unwrap();
        assert_eq!(length.seek(SeekFrom::End(0)).unwrap(), 10);
        length.write_all(&[0; 5]).unwrap();
        assert_eq!(length.whole, 15);
    }
}
