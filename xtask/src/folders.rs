//! The folders of the tests: one with a file of each kind, one of photographs and one with too many files.

use std::fs;
use std::path::Path;
use std::thread;

use anyhow::Context;
use image::{Rgb, RgbImage, imageops};

use crate::fixtures::{card, jpeg, photo};
use crate::videos::ffmpeg;

/// One more than the changes that `bench browse` measures.
pub const PHOTOS: u32 = 21;
const MANY: u32 = 10_000;

/// Makes the folders in `folder`, with the samples that are already there.
pub fn make(folder: &Path) -> anyhow::Result<()> {
    mixed(folder)?;
    photos(&folder.join("folder-12mp"))?;
    many(&folder.join("folder-10000"))
}

/// The folder of FR-03/AC-1.
fn mixed(samples: &Path) -> anyhow::Result<()> {
    let folder = samples.join("folder-mixed");
    fs::create_dir_all(&folder)?;
    fs::copy(samples.join("image/sample.jpg"), folder.join("a.jpg"))?;
    fs::copy(samples.join("video/h264-aac.mp4"), folder.join("b.mp4"))?;
    ffmpeg(
        "-f lavfi",
        &[Path::new("sine=frequency=440:duration=3")],
        "-c:a libmp3lame",
        &folder.join("c.mp3"),
    )?;
    fs::copy(samples.join("image/sample.png"), folder.join("d.png"))?;
    Ok(())
}

/// The same photograph with a mark that says which one it is: the first ones have it at the left.
fn photos(folder: &Path) -> anyhow::Result<()> {
    const MARK: u32 = 180;
    fs::create_dir_all(folder)?;
    let photo = photo(4000, 3000);
    thread::scope(|scope| {
        let threads: Vec<_> = (1..=PHOTOS)
            .map(|number| {
                let mut photo = photo.clone();
                scope.spawn(move || -> anyhow::Result<()> {
                    let mark = RgbImage::from_pixel(MARK, MARK, Rgb([250, 250, 250]));
                    imageops::replace(&mut photo, &mark, i64::from((number - 1) * MARK), 0);
                    let path = folder.join(format!("IMG_{number}.jpg"));
                    Ok(fs::write(path, jpeg(&photo, None, None)?)?)
                })
            })
            .collect();
        threads.into_iter().try_for_each(|thread| {
            thread
                .join()
                .ok()
                .context("a photograph could not be made")?
        })
    })
}

fn many(folder: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let picture = jpeg(&card(160, 100), None, None)?;
    for number in 1..=MANY {
        fs::write(folder.join(format!("IMG_{number}.jpg")), &picture)?;
    }
    Ok(())
}
