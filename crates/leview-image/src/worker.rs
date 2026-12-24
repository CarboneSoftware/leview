//! The image worker: a process that reads one file, keeps its picture and draws what is asked.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek};

use leview_core::ipc::{
    Done, HandleValue, ImageCommand, ImageInfo, Outcome, Reply, Request, read_message,
    write_message,
};
use leview_core::limits::{IMAGE_FILE_BYTES, check_file_size};
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind};
use leview_win::process;
use leview_win::shm::Canvas;

use crate::decode::{Decoded, decode};
use crate::failure;
use crate::render::Picture;

/// Answers requests until the UI process closes the pipe.
pub fn run() -> io::Result<()> {
    process::prepare_worker();
    let mut requests = BufReader::new(io::stdin().lock());
    let mut replies = io::stdout().lock();
    let mut worker = ImageWorker::default();
    while let Some(Request { id, command }) = read_message(&mut requests)? {
        match command {
            ImageCommand::Open {
                file,
                extension,
                fit,
                section,
            } => {
                let outcome = worker.open(file, &extension, fit, section).into();
                write_message(&mut replies, &Reply { id, outcome })?;
            }
            ImageCommand::Render {
                region,
                out,
                section,
            } => {
                let outcome: Outcome<Done> = worker.render(region, out, section).into();
                write_message(&mut replies, &Reply { id, outcome })?;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct ImageWorker {
    picture: Option<Picture>,
}

impl ImageWorker {
    fn open(
        &mut self,
        file: HandleValue,
        extension: &str,
        fit: Size,
        section: HandleValue,
    ) -> Result<ImageInfo, Error> {
        // Its memory may be needed for the next one.
        self.picture = None;
        let Decoded {
            format,
            picture,
            bit_depth,
            pages,
            animated,
        } = decode(&read(process::receive_file(file)?)?, extension)?;

        let [width, height] = picture.size();
        let rendered = picture::fitted([width, height], fit);
        let mut canvas = Canvas::receive(section, picture::byte_length(rendered))?;
        picture.render([0, 0, width, height], rendered, canvas.bytes())?;
        let info = ImageInfo {
            format,
            width,
            height,
            bit_depth,
            has_alpha: picture.is_transparent(),
            pages,
            animated,
            rendered,
        };
        self.picture = Some(picture);
        Ok(info)
    }

    fn render(&self, region: [u32; 4], out: Size, section: HandleValue) -> Result<Done, Error> {
        let mut canvas = Canvas::receive(section, picture::byte_length(out))?;
        let picture = self
            .picture
            .as_ref()
            .ok_or_else(|| failure(ErrorKind::Internal, "no picture is open"))?;
        picture.render(region, out, canvas.bytes())?;
        Ok(Done {})
    }
}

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
