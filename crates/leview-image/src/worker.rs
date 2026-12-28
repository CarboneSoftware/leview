//! The image worker: a process that reads one file, keeps its picture and draws what is asked. It also reads
//! those that may come next.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use leview_core::formats::FormatId;
use leview_core::ipc::{
    Done, ExportMetadata, FRAME_SLOTS, FrameInfo, HandleValue, ImageCommand, ImageEvent, ImageInfo,
    Outcome, PREFETCHED, Reply, Request, SongInfo, read_message, write_message,
};
use leview_core::limits::{IMAGE_FILE_BYTES, check_file_size};
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind, trace};
use leview_win::process;
use leview_win::shm::Canvas;
use serde::Serialize;

use crate::animate::Animation;
use crate::decode::{Decoded, decode, frames};
use crate::metadata::attached;
use crate::metadata::saved::Original;
use crate::render::Picture;
use crate::song::{self, Tags};
use crate::{failure, metadata};

/// Answers requests until the UI process closes the pipe.
pub fn run() -> io::Result<()> {
    process::prepare_worker();
    let mut requests = BufReader::new(io::stdin().lock());
    let mut worker = ImageWorker::default();
    while let Some(Request { id, command }) = read_message(&mut requests)? {
        match command {
            ImageCommand::Open {
                file,
                extension,
                fit,
                section,
            } => reply(id, worker.open(file, extension, fit, section))?,
            ImageCommand::Render {
                region,
                out,
                section,
            } => reply(id, worker.render(region, out, section))?,
            ImageCommand::Prefetch {
                key,
                file,
                extension,
                fit,
            } => reply(id, worker.prefetch(key, file, extension, fit))?,
            ImageCommand::UsePrefetched { key, section } => {
                reply(id, worker.use_prefetched(key, section))?;
            }
            ImageCommand::Animate { fit, sections } => reply(id, worker.animate(fit, sections))?,
            ImageCommand::Release { slot } => worker.release(slot),
            ImageCommand::Close => {
                worker.close();
                reply(id, Ok(Done {}))?;
            }
            ImageCommand::Song {
                file,
                extension,
                fit,
                section,
            } => reply(id, song(file, &extension, fit, section))?,
            ImageCommand::Metadata { file } => reply(
                id,
                process::receive_file(file)
                    .map_err(Error::from)
                    .and_then(metadata::read),
            )?,
            ImageCommand::Frame { index, section } => reply(id, worker.frame(index, section))?,
            ImageCommand::ExportMetadata {
                width,
                height,
                hides,
            } => reply(id, worker.export_metadata([width, height], hides))?,
        }
    }
    Ok(())
}

fn reply<T: Serialize>(id: u64, result: Result<T, Error>) -> io::Result<()> {
    let outcome = Outcome::from(result);
    // An animation writes too, from its own thread: each message is written at once.
    write_message(&mut io::stdout(), &Reply { id, outcome })
}

fn tell(event: ImageEvent) {
    // If nobody listens, the UI process has ended and this one is about to.
    if let Err(error) = write_message(&mut io::stdout(), &event) {
        trace::failure("event_failed", &error);
    }
}

#[derive(Default)]
struct ImageWorker {
    // First, so that its thread has ended when the rest goes away.
    animation: Option<Animation>,
    open: Option<Opened>,
    /// The oldest one is the first.
    prefetched: VecDeque<Prefetched>,
}

/// The picture on screen. Nothing keeps its file open, so that other programs can move it or its folder.
struct Opened {
    info: ImageInfo,
    picture: Picture,
    /// The file, if it is an animation: its frames are decoded while it plays.
    bytes: Option<Arc<Vec<u8>>>,
    /// What goes with the picture if it is saved.
    metadata: Original,
}

struct Prefetched {
    key: u64,
    info: ImageInfo,
    /// The picture reduced to fit.
    pixels: Vec<u8>,
}

impl ImageWorker {
    fn open(
        &mut self,
        file: HandleValue,
        extension: String,
        fit: Size,
        section: HandleValue,
    ) -> Result<ImageInfo, Error> {
        // Their memory may be needed for the next one.
        self.close();
        let bytes = read(process::receive_file(file)?)?;
        let decoded = decode(&bytes, &extension)?;
        let (metadata, density) = about(&bytes, decoded.format);
        let info = describe(&decoded, &bytes, density, fit);
        let mut canvas = Canvas::receive(section, picture::byte_length(info.rendered))?;
        draw_whole(&decoded.picture, info.rendered, canvas.bytes())?;
        self.open = Some(Opened {
            metadata,
            info: info.clone(),
            picture: decoded.picture,
            bytes: info.animated.then(|| Arc::new(bytes)),
        });
        Ok(info)
    }

    fn close(&mut self) {
        self.animation = None;
        self.open = None;
    }

    fn render(&mut self, region: [u32; 4], out: Size, section: HandleValue) -> Result<Done, Error> {
        let mut canvas = Canvas::receive(section, picture::byte_length(out))?;
        let opened = self.open.as_ref().ok_or_else(nothing_open)?;
        opened.picture.render(region, out, canvas.bytes())?;
        Ok(Done {})
    }

    fn prefetch(
        &mut self,
        key: u64,
        file: HandleValue,
        extension: String,
        fit: Size,
    ) -> Result<Done, Error> {
        let file = process::receive_file(file)?;
        while self.prefetched.len() >= PREFETCHED {
            self.prefetched.pop_front();
        }
        let bytes = read(file)?;
        let decoded = decode(&bytes, &extension)?;
        let (_, density) = about(&bytes, decoded.format);
        let info = describe(&decoded, &bytes, density, fit);
        let mut pixels = Vec::new();
        let length = picture::byte_length(info.rendered);
        pixels
            .try_reserve_exact(length)
            .map_err(|error| failure(ErrorKind::TooLarge, error))?;
        pixels.resize(length, 0);
        draw_whole(&decoded.picture, info.rendered, &mut pixels)?;
        self.prefetched.push_back(Prefetched { key, info, pixels });
        Ok(Done {})
    }

    fn use_prefetched(&mut self, key: u64, section: HandleValue) -> Result<ImageInfo, Error> {
        self.close();
        let place = self.prefetched.iter().position(|file| file.key == key);
        let Prefetched { info, pixels, .. } = place
            .and_then(|place| self.prefetched.remove(place))
            .ok_or_else(|| failure(ErrorKind::Internal, "it is not prefetched"))?;
        Canvas::receive(section, pixels.len())?
            .bytes()
            .copy_from_slice(&pixels);
        Ok(info)
    }

    fn animate(&mut self, fit: Size, sections: [HandleValue; FRAME_SLOTS]) -> Result<Done, Error> {
        self.animation = None;
        let Opened { info, bytes, .. } = self.open.as_ref().ok_or_else(nothing_open)?;
        let bytes = bytes
            .clone()
            .ok_or_else(|| failure(ErrorKind::Internal, "it does not move"))?;
        let out = picture::fitted([info.width, info.height], fit);
        let length = picture::byte_length(out);
        let [first, second, third, fourth] =
            sections.map(|section| Canvas::receive(section, length));
        let animation = Animation::start(
            bytes,
            info.format,
            out,
            [first?, second?, third?, fourth?],
            tell,
        )?;
        self.animation = Some(animation);
        Ok(Done {})
    }

    fn frame(&self, index: u32, section: HandleValue) -> Result<FrameInfo, Error> {
        let Opened { info, bytes, .. } = self.open.as_ref().ok_or_else(nothing_open)?;
        let bytes = bytes
            .as_ref()
            .ok_or_else(|| failure(ErrorKind::Internal, "it does not move"))?;
        let size = [info.width, info.height];
        let mut canvas = Canvas::receive(section, picture::byte_length(size))?;
        let picture = catch_unwind(AssertUnwindSafe(|| {
            frames(bytes, info.format)?.picture(index)
        }))
        .unwrap_or_else(|_| Err(failure(ErrorKind::Damaged, "panic in a frame")))?;
        draw_whole(&picture, size, canvas.bytes())?;
        Ok(FrameInfo {
            has_alpha: picture.is_transparent(),
        })
    }

    fn export_metadata(&self, size: Size, hides: bool) -> Result<ExportMetadata, Error> {
        let opened = self.open.as_ref().ok_or_else(nothing_open)?;
        Ok(opened.metadata.for_size(size, hides))
    }

    fn release(&self, slot: usize) {
        if let Some(animation) = &self.animation {
            animation.release(slot);
        }
    }
}

/// A cover that cannot be shown is as if it were not there.
fn song(
    file: HandleValue,
    extension: &str,
    fit: Size,
    section: Option<HandleValue>,
) -> Result<SongInfo, Error> {
    let mut file = process::receive_file(file)?;
    let mut canvas = section
        .map(|section| Canvas::receive(section, picture::byte_length(fit)))
        .transpose()?;
    let Tags {
        title,
        artist,
        album,
        duration,
        cover,
    } = song::read(&mut file, extension, canvas.is_some())?;
    // Other programs can move it while its cover is drawn.
    drop(file);
    let cover = cover.zip(canvas.as_mut()).and_then(|(cover, canvas)| {
        draw_cover(&cover, fit, canvas.bytes())
            .inspect_err(|error| trace::failure("cover_failed", error))
            .ok()
    });
    Ok(SongInfo {
        title,
        artist,
        album,
        duration_ms: duration.and_then(|duration| duration.as_millis().try_into().ok()),
        cover,
    })
}

/// It has the limits of any other image. Only its first picture is drawn, if it moves.
fn draw_cover(cover: &[u8], fit: Size, canvas: &mut [u8]) -> Result<Size, Error> {
    check_file_size(cover.len() as u64)?;
    let picture = decode(cover, "")?.picture;
    let out = picture::fitted(picture.size(), fit);
    let canvas = canvas
        .get_mut(..picture::byte_length(out))
        .ok_or_else(|| failure(ErrorKind::Internal, "it does not fit"))?;
    draw_whole(&picture, out, canvas)?;
    Ok(out)
}

fn nothing_open() -> Error {
    failure(ErrorKind::Internal, "no picture is open")
}

/// What goes with a picture if it is saved, and its dots per inch. Some broken files make a decoder panic, and their picture
/// can be seen.
fn about(bytes: &[u8], format: FormatId) -> (Original, Option<[u32; 2]>) {
    let read = || {
        let original = Original::read(bytes, format);
        let density = original.density(bytes, format);
        (original, density)
    };
    catch_unwind(AssertUnwindSafe(read)).unwrap_or_default()
}

fn describe(decoded: &Decoded, bytes: &[u8], density: Option<[u32; 2]>, fit: Size) -> ImageInfo {
    let [width, height] = decoded.picture.size();
    ImageInfo {
        format: decoded.format,
        width,
        height,
        bit_depth: decoded.bit_depth,
        pixel_bits: decoded.pixel_bits,
        has_alpha: decoded.picture.is_transparent(),
        pages: decoded.pages,
        animated: decoded.animated,
        unseen: decoded.unseen.clone(),
        attached: attached::find(bytes, decoded.format),
        density,
        rendered: picture::fitted([width, height], fit),
    }
}

fn draw_whole(picture: &Picture, out: Size, canvas: &mut [u8]) -> Result<(), Error> {
    let [width, height] = picture.size();
    picture.render([0, 0, width, height], out, canvas)
}

/// The file closes at the end.
fn read(mut file: File) -> Result<Vec<u8>, Error> {
    let length = file.metadata()?.len();
    check_file_size(length)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length as usize + 1)
        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
    // The UI process has read the beginning, and both share the place where they are in the file.
    file.rewind()?;
    // Another program may be making it longer.
    file.take(IMAGE_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    check_file_size(bytes.len() as u64)?;
    Ok(bytes)
}
