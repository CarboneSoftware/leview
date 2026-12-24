//! The UI side of the workers with real worker processes. Needs the files of `cargo xtask fixtures`, and
//! opens no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::path::PathBuf;
use std::{fs, thread};

use common::workers::ImageWorker;
use common::{STAGE, fixture, open, wait, worker};
use leview_core::ErrorKind;
use leview_core::formats::FormatId;
use leview_core::picture::byte_length;

fn refused(worker: &ImageWorker, path: impl Into<PathBuf>) -> ErrorKind {
    match wait(worker.open(path.into(), STAGE)) {
        Ok(_) => panic!("it should not open"),
        Err(error) => error.kind,
    }
}

#[test]
fn an_image_is_opened_and_drawn_with_other_sizes() {
    let worker = worker();
    let opened = open(&worker, "photo-12mp.jpg").unwrap();
    assert_eq!(opened.info.format, FormatId::Jpeg);
    assert_eq!([opened.info.width, opened.info.height], [4000, 3000]);
    assert_eq!(opened.pixels.size, [1008, 756]);
    assert_eq!(opened.pixels.bytes.len(), byte_length([1008, 756]));

    let part = wait(worker.render([2000, 1500, 400, 300], [200, 150])).unwrap();
    assert_eq!(part.bytes.len(), byte_length([200, 150]));
    assert!(part.bytes.iter().any(|byte| *byte != part.bytes[0]));
    assert!(wait(worker.render([3999, 0, 2, 1], [1, 1])).is_err());

    // Another file in the same worker, smaller than the stage.
    let opened = open(&worker, "sample.png").unwrap();
    assert_eq!(opened.pixels.size, [640, 400]);
    // Blue, green and red of its first corner.
    assert_eq!(opened.pixels.bytes[..4], [40, 40, 220, 255]);
}

#[test]
fn each_problem_has_its_reason() {
    let worker = worker();
    for (name, kind) in [
        ("truncated.jpg", ErrorKind::Damaged),
        ("empty.jpg", ErrorKind::Damaged),
        ("not-an-image.jpg", ErrorKind::Unsupported),
        ("too-large.png", ErrorKind::TooLarge),
    ] {
        assert_eq!(refused(&worker, fixture(name)), kind, "{name}");
    }
    assert_eq!(
        refused(&worker, r"C:\Leview tests\nothing here.jpg"),
        ErrorKind::NotFound
    );
    assert_eq!(
        refused(&worker, std::env::temp_dir()),
        ErrorKind::Unsupported
    );
    // None of them affects the next one.
    assert!(open(&worker, "png-named.jpg").is_ok());
}

/// 2,000 files that are cut or altered, of every format. Each one must give an image or an error.
#[test]
fn broken_files_always_have_an_answer() {
    const FILES: [&str; 20] = [
        "animated.gif",
        "animated.webp",
        "cmyk.jpg",
        "colour-16.tif",
        "deep.png",
        "gray-transparent.tif",
        "ink.tif",
        "jpeg-tiles.tif",
        "lossy-transparent.webp",
        "lossy.webp",
        "progressive.jpg",
        "run-length.bmp",
        "sample.gif",
        "sample.ico",
        "sample.jpg",
        "sample.png",
        "sample.webp",
        "several-sizes.ico",
        "table-4.tif",
        "white-is-zero.tif",
    ];
    const EACH: u64 = 100;

    let folder = std::env::temp_dir().join(format!("leview-broken-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let tested = thread::scope(|scope| {
        let threads: Vec<_> = FILES
            .chunks(5)
            .enumerate()
            .map(|(index, names)| {
                let path = folder.join(format!("{index}.bin"));
                scope.spawn(move || {
                    let worker = worker();
                    let (mut opened, mut refused) = (0, 0);
                    for name in names {
                        let whole = fs::read(fixture(name)).unwrap();
                        for seed in 0..EACH {
                            fs::write(&path, broken(&whole, seed)).unwrap();
                            match wait(worker.open(path.clone(), [200, 200])) {
                                Ok(_) => opened += 1,
                                Err(error) => {
                                    assert_ne!(
                                        error.kind,
                                        ErrorKind::Internal,
                                        "{name} {seed}: {error}"
                                    );
                                    refused += 1;
                                }
                            }
                        }
                    }
                    // The same worker, or the one after the last crash, still opens a good one.
                    open(&worker, "sample.png").unwrap();
                    (opened, refused)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .fold((0, 0), |sum, (opened, refused)| {
                (sum.0 + opened, sum.1 + refused)
            })
    });
    fs::remove_dir_all(folder).unwrap();
    assert_eq!(tested.0 + tested.1, 2000);
    assert!(tested.0 > 0 && tested.1 > 0, "{tested:?}");
}

/// A cut, or some bytes changed, most of them near the beginning, where the structure is. The same `seed`
/// gives the same file.
fn broken(whole: &[u8], seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    let mut bytes = whole.to_vec();
    if seed.is_multiple_of(4) {
        bytes.truncate(random(whole.len()));
        return bytes;
    }
    for _ in 0..=random(12) {
        let reach = if random(3) == 0 {
            whole.len()
        } else {
            whole.len().min(400)
        };
        let place = random(reach);
        bytes[place] = match random(4) {
            0 => 0,
            1 => 0xFF,
            2 => bytes[place] ^ (1 << random(8)),
            _ => random(256) as u8,
        };
    }
    bytes
}
