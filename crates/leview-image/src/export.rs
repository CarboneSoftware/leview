//! The export worker: a process that writes one picture in one file, or says how large the file would be, and ends. It
//! gets the pixels, the metadata and the file from the UI process, and knows nothing else (architecture, section 5.3).

use std::cell::Cell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{PixelType, ResizeOptions, Resizer};
use leview_core::edit::EditDoc;
use leview_core::ipc::{
    Block, Edits, ExportCommand, ExportEvent, ExportMetadata, Exported, HandleValue, Outcome,
    Reply, Request, read_message, write_message,
};
use leview_core::limits::check_image_size;
use leview_core::picture::{self, Size};
use leview_core::save::ExportOptions;
use leview_core::{Error, ErrorKind, trace};
use leview_win::drawing::Painter;
use leview_win::letters::OwnFonts;
use leview_win::process;
use leview_win::shm::Lent;

use crate::compose::{Over, Source, compose, divide, multiply, room};
use crate::encode::{Pixels, encode};
use crate::failure;

/// The parts of the work that drawing the edits and changing the size are.
const EDITING: f32 = 0.4;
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
        edit,
        fonts,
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
        export(
            pixels,
            size,
            (edit, fonts),
            &options,
            &metadata,
            file,
            &tell,
        )
    }))
    .unwrap_or_else(|_| Err(failure(ErrorKind::Internal, "panic")));
    let outcome = Outcome::from(result.map(|bytes| Exported { bytes }));
    write_message(&mut io::stdout(), &Reply { id, outcome })
}

fn export(
    pixels: HandleValue,
    size: Size,
    (edit, fonts): (Option<Block>, Vec<Block>),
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
    let mut start = 0.0;
    let edited = match edit {
        None => None,
        Some(edit) => {
            start = EDITING;
            Some(draw(&lent, size, edit, fonts, &|done| {
                tell(EDITING * done)
            })?)
        }
    };
    let (edited, size) = match edited {
        Some((edited, size)) => (Some(edited), size),
        None => (None, size),
    };
    let resized;
    let saved = if options.size() == size {
        Pixels::new(size, edited.as_deref().unwrap_or(lent.bytes()))?
    } else {
        resized = match edited {
            Some(edited) => resize_own(edited, size, options.size())?,
            None => {
                let whole = Pixels::new(size, lent.bytes())?;
                resize(lent.bytes(), size, options.size(), whole.is_transparent())?
            }
        };
        start += RESIZING;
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

/// What the user has done to a picture, ready to be drawn. The letters come with it, because there may be no fonts here.
pub(crate) fn receive_edits(edit: Block, fonts: Vec<Block>) -> Result<(EditDoc, Over), Error> {
    let receive = |Block { section, length }| Lent::receive(section, length);
    // First, so that all of them close whatever happens.
    let fonts: Vec<_> = fonts.into_iter().map(receive).collect();
    let edit = receive(edit)?;
    let Edits { doc, lettering } = serde_json::from_slice(edit.bytes())
        .map_err(|error| failure(ErrorKind::Internal, error))?;
    let fonts = fonts.into_iter().collect::<io::Result<Vec<_>>>()?;
    let mut texts: HashMap<_, _> = lettering.texts.into_iter().collect();
    // Without texts, DirectWrite is not needed.
    let fonts = (!texts.is_empty())
        .then(|| OwnFonts::lent(&fonts, &lettering.faces))
        .transpose()?;
    let over = Over::new(&doc.objects, |object, _| {
        let letters = fonts.as_ref().zip(texts.remove(&object.id));
        let (fonts, runs) =
            letters.ok_or_else(|| failure(ErrorKind::Internal, "letters are missing"))?;
        Ok(Arc::new(fonts.letters(runs)?))
    })?;
    Ok((doc, over))
}

/// All of an edited picture, with its own size.
fn draw(
    lent: &Lent,
    size: Size,
    edit: Block,
    fonts: Vec<Block>,
    tell: &dyn Fn(f32),
) -> Result<(Vec<u8>, Size), Error> {
    let (doc, over) = receive_edits(edit, fonts)?;
    let is_transparent = Pixels::new(size, lent.bytes())?.is_transparent();
    let source = Source::new(lent.bytes(), size, is_transparent)?;
    let new = doc.size(size);
    let mut canvas = room(new)?;
    compose(
        &source,
        &doc,
        &over,
        &mut Painter::new()?,
        &mut canvas,
        tell,
    )?;
    Ok((canvas, new))
}

/// The same as [`resize`] with a picture that nobody else needs. The resizer has a picture of its own between the first one
/// and the last one, and it would also make a copy of one that is transparent. With the largest ones there is no memory for
/// that.
fn resize_own(mut bytes: Vec<u8>, size: Size, new: Size) -> Result<Vec<u8>, Error> {
    if !Pixels::new(size, &bytes)?.is_transparent() {
        return resize(&bytes, size, new, false);
    }
    multiply(&mut bytes);
    let mut resized = resize(&bytes, size, new, false)?;
    drop(bytes);
    divide(&mut resized);
    Ok(resized)
}

/// The picture with another size.
fn resize(
    bytes: &[u8],
    [width, height]: Size,
    new: Size,
    is_transparent: bool,
) -> Result<Vec<u8>, Error> {
    let internal = |error: &dyn std::fmt::Display| failure(ErrorKind::Internal, error);
    let source =
        ImageRef::new(width, height, bytes, PixelType::U8x4).map_err(|error| internal(&error))?;
    let mut drawn = Image::from_vec_u8(new[0], new[1], room(new)?, PixelType::U8x4)
        .map_err(|error| internal(&error))?;
    // The colour of a transparent pixel must not stain those next to it.
    let options = ResizeOptions::new().use_alpha(is_transparent);
    Resizer::new()
        .resize(&source, &mut drawn, &options)
        .map_err(|error| internal(&error))?;
    Ok(drawn.into_vec())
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
        for resized in [
            resize(&bytes, [4, 4], [1, 1], true).unwrap(),
            resize_own(bytes.clone(), [4, 4], [1, 1]).unwrap(),
        ] {
            assert!(resized[..3].iter().all(|value| *value > 250), "{resized:?}");
            assert!(resized[3].abs_diff(128) < 3);
        }
    }

    #[test]
    fn a_picture_of_our_own_is_resized_as_any_other() {
        for least in [255, 40] {
            let pixels = (0..90 * 70_u32).map(|at| {
                let (x, y) = (at % 90, at / 90);
                [x * 2, y * 3, 200 - x, (least + x * 3 + y).min(255)]
            });
            let bytes: Vec<u8> = pixels.flatten().map(|level| level as u8).collect();
            for new in [[45, 35], [31, 80], [120, 100]] {
                let one = resize(&bytes, [90, 70], new, least < 255).unwrap();
                let own = resize_own(bytes.clone(), [90, 70], new).unwrap();
                let far = one.iter().zip(&own).map(|(a, b)| a.abs_diff(*b)).max();
                // The resizer rounds once more.
                assert!(far.unwrap() <= 4, "{new:?} {far:?}");
            }
        }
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
