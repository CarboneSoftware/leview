//! The UI side of the workers with real worker processes. Needs the files of `cargo xtask fixtures`, and
//! opens no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use common::workers::{Frame, Frames, ImageWorker};
use common::{STAGE, fixture, next_frame, open, sample, wait, worker};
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
    // With its edges repeated around it.
    assert_eq!(opened.pixels.bytes.len(), byte_length([1010, 758]));

    let part = wait(worker.render([2000, 1500, 400, 300], [200, 150])).unwrap();
    assert_eq!(part.bytes.len(), byte_length([202, 152]));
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

#[test]
fn a_prefetched_file_opens_as_any_other_and_can_be_enlarged() {
    let folder = std::env::temp_dir().join(format!("leview-prefetch-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let [photo, card] = [("photo-12mp.jpg", "a.jpg"), ("sample.png", "b.png")].map(|(from, to)| {
        fs::copy(fixture(from), folder.join(to)).unwrap();
        folder.join(to)
    });
    let plain = worker();
    let expected = [&photo, &card].map(|path| wait(plain.open(path.clone(), STAGE)).unwrap());
    let part = ([1000, 700, 300, 200], [600, 400]);
    let expected_part = wait(plain.render(part.0, part.1)).err().unwrap();
    assert_eq!(
        expected_part.kind,
        ErrorKind::Internal,
        "it is another file"
    );

    let worker = worker();
    wait(worker.open(fixture("animated.gif"), STAGE)).unwrap();
    worker.prefetch(
        vec![photo.clone(), folder.join("none.jpg"), card.clone()],
        STAGE,
    );
    // The request that comes after them waits for what is being prefetched.
    thread::sleep(Duration::from_secs(2));
    let opened = wait(worker.open(photo.clone(), [100, 100])).unwrap();
    assert_eq!(
        opened.pixels.size,
        [1008, 756],
        "it is the one that was ready"
    );
    for (path, expected) in [&photo, &card].into_iter().zip(&expected) {
        let opened = wait(worker.open(path.clone(), STAGE)).unwrap();
        assert_eq!(opened.info, expected.info);
        assert!(opened.pixels.bytes == expected.pixels.bytes);
    }
    // The whole picture is read when it is needed.
    let small = wait(worker.render([0, 0, 320, 200], [320, 200])).unwrap();
    wait(plain.open(card.clone(), STAGE)).unwrap();
    let expected = wait(plain.render([0, 0, 320, 200], [320, 200])).unwrap();
    assert!(small.bytes == expected.bytes);

    // One that has changed since then is read again.
    worker.prefetch(vec![card.clone()], STAGE);
    thread::sleep(Duration::from_secs(1));
    fs::copy(&photo, &card).unwrap();
    let opened = wait(worker.open(card.clone(), STAGE)).unwrap();
    assert_eq!(opened.info.format, FormatId::Jpeg);

    // And one that changes while it is on screen is not mixed with what it was, also if its new picture has the
    // same size, as the last one here.
    for (before, after) in [
        ("photo-12mp.jpg", "sample.png"),
        ("sample.png", "transparent.png"),
    ] {
        fs::copy(fixture(before), &photo).unwrap();
        worker.prefetch(vec![photo.clone()], STAGE);
        thread::sleep(Duration::from_secs(2));
        let old = wait(worker.open(photo.clone(), STAGE)).unwrap();
        fs::copy(fixture(after), &photo).unwrap();
        for _ in 0..2 {
            let changed = wait(worker.render([0, 0, 320, 200], [320, 200]));
            assert_eq!(changed.err().unwrap().kind, ErrorKind::Damaged, "{after}");
        }
        // Opened again, it is the new one.
        let new = wait(worker.open(photo.clone(), STAGE)).unwrap();
        assert_eq!(new.pixels.size, [640, 400]);
        assert_eq!(new.pixels.size == old.pixels.size, before == "sample.png");
        assert!(new.pixels.bytes != old.pixels.bytes);
        assert!(wait(worker.render([0, 0, 320, 200], [320, 200])).is_ok());
    }
    fs::remove_dir_all(folder).unwrap();
}

/// Windows does not let anybody rename a folder with an open file.
#[test]
fn no_file_stays_open_while_its_picture_is_on_screen() {
    let parent = std::env::temp_dir().join(format!("leview-rename-{}", std::process::id()));
    let mut folder = parent.join("0");
    fs::create_dir_all(&folder).unwrap();
    for name in ["sample.png", "sample.jpg", "animated.gif"] {
        fs::copy(fixture(name), folder.join(name)).unwrap();
    }
    let mut rename = |number: u32| {
        let next = parent.join(number.to_string());
        fs::rename(&folder, &next).unwrap();
        folder = next;
        folder.clone()
    };
    let worker = worker();
    let folder = rename(1);
    wait(worker.open(folder.join("sample.png"), STAGE)).unwrap();
    let folder = rename(2);
    assert!(wait(worker.render([0, 0, 320, 200], [320, 200])).is_ok());

    worker.prefetch(vec![folder.join("sample.jpg")], STAGE);
    thread::sleep(Duration::from_secs(1));
    rename(3);
    let folder = rename(2);
    wait(worker.open(folder.join("sample.jpg"), STAGE)).unwrap();
    let folder = rename(4);

    wait(worker.open(folder.join("animated.gif"), STAGE)).unwrap();
    rename(5);
    // Also when it plays again.
    for _ in 0..2 {
        let mut frames = worker.animate(STAGE);
        for _ in 0..8 {
            next(&mut frames);
        }
    }
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn only_the_last_of_many_files_matters() {
    let worker = worker();
    for number in 1..=8 {
        let photo = sample("folder-12mp", &format!("IMG_{number}.jpg"));
        // Nobody waits for it.
        drop(worker.open(photo, STAGE));
    }
    let opened = open(&worker, "sample.png").unwrap();
    assert_eq!(opened.pixels.size, [640, 400]);
}

/// Where the dot of the moving samples is, from 0 to 5.
fn dot(frame: &Frame) -> usize {
    let [width, _] = frame.pixels.whole_size();
    let red = |place: &usize| {
        let pixel = (51 * width as usize + 21 + place * 24) * 4;
        frame.pixels.bytes[pixel + 2] > 180
    };
    (0..6).find(red).expect("a frame without a dot")
}

fn next(frames: &mut Frames) -> Frame {
    next_frame(frames).expect("the animation has ended")
}

#[test]
fn animations_play_in_order_again_and_again_at_their_speed() {
    let worker = worker();
    for name in ["animated.gif", "animated.png"] {
        assert!(open(&worker, name).unwrap().info.animated, "{name}");
        let mut frames = worker.animate(STAGE);
        for number in 0..15 {
            let frame = next(&mut frames);
            assert_eq!(frame.pixels.size, [160, 100]);
            assert_eq!(dot(&frame), number % 6, "{name}");
            assert_eq!(frame.delay, Duration::from_millis(100), "{name}");
        }
    }
    assert!(open(&worker, "animated.webp").unwrap().info.animated);
    let mut frames = worker.animate([100, 100]);
    let sizes: Vec<_> = (0..8).map(|_| next(&mut frames).pixels.size).collect();
    assert!(sizes.iter().all(|size| *size == sizes[0] && size[0] <= 100));
    let expected = webp_delays(&fs::read(fixture("animated.webp")).unwrap());
    assert!(expected.len() > 1);
    let mut frames = worker.animate(STAGE);
    // Its second round too.
    for delay in expected.iter().chain(&expected) {
        assert_eq!(next(&mut frames).delay, *delay, "{expected:?}");
    }
}

/// How long each frame of a WebP stays, as its chunks say.
fn webp_delays(file: &[u8]) -> Vec<Duration> {
    let number = |bytes: &[u8]| {
        (0..).zip(bytes).fold(0, |sum, (place, byte)| {
            sum | u32::from(*byte) << (8 * place)
        })
    };
    let mut delays = Vec::new();
    // After `RIFF`, the length and `WEBP`, each chunk has a name, a length and that many bytes, made even.
    let mut rest = &file[12..];
    while rest.len() > 8 {
        let (name, length) = (&rest[..4], number(&rest[4..8]) as usize);
        if name == b"ANMF" {
            // After its place and its size, three bytes each.
            delays.push(Duration::from_millis(number(&rest[20..23]).into()));
        }
        rest = rest
            .get(8 + length.next_multiple_of(2)..)
            .unwrap_or_default();
    }
    delays
}

#[test]
fn an_animation_that_nobody_looks_at_waits_and_does_not_disturb() {
    let worker = worker();
    open(&worker, "many-frames.gif").unwrap();
    let mut frames = worker.animate(STAGE);
    // As a pause does: the frames stay with who has them.
    let held: Vec<_> = (0..4).map(|_| next(&mut frames)).collect();
    thread::sleep(Duration::from_millis(500));
    assert!(frames.try_recv().is_err(), "there is no place for another");
    // Meanwhile the worker answers.
    assert!(wait(worker.render([0, 0, 160, 100], [80, 50])).is_ok());
    drop(held);
    next(&mut frames);

    // Another file ends it.
    open(&worker, "sample.png").unwrap();
    while next_frame(&mut frames).is_some() {}
    let mut frames = worker.animate(STAGE);
    assert!(next_frame(&mut frames).is_none(), "it does not move");
}

/// The worker does one thing at a time, and another file could make it crash.
#[test]
fn nothing_is_prefetched_while_an_animation_plays() {
    let worker = worker();
    open(&worker, "animated.gif").unwrap();
    let mut frames = worker.animate(STAGE);
    next(&mut frames);
    worker.prefetch(vec![fixture("photo-12mp.jpg")], STAGE);
    for _ in 0..30 {
        next(&mut frames);
    }
    thread::sleep(Duration::from_secs(1));
    let opened = wait(worker.open(fixture("photo-12mp.jpg"), [100, 100])).unwrap();
    assert_eq!(opened.pixels.size, [100, 75], "it was not ready");
}

#[test]
fn an_animation_that_is_cut_plays_what_it_has() {
    let whole = fs::read(fixture("many-frames.gif")).unwrap();
    let path = std::env::temp_dir().join(format!("leview-cut-{}.gif", std::process::id()));
    fs::write(&path, &whole[..whole.len() / 20]).unwrap();
    let worker = worker();
    wait(worker.open(path.clone(), STAGE)).unwrap();
    let mut frames = worker.animate(STAGE);
    for _ in 0..60 {
        next(&mut frames);
    }
    remove(&path);
}

fn remove(path: &Path) {
    fs::remove_file(path).unwrap();
}

/// 2,100 files that are cut or altered, of every format. Each one must give an image or an error.
#[test]
fn broken_files_always_have_an_answer() {
    const FILES: [&str; 21] = [
        "animated.gif",
        "animated.png",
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
                                Ok(file) => {
                                    opened += 1;
                                    if file.info.animated {
                                        // It may end soon, but it ends.
                                        let mut frames = worker.animate([200, 200]);
                                        let more = || next_frame(&mut frames);
                                        std::iter::from_fn(more).take(8).for_each(drop);
                                    }
                                }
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
    assert_eq!(tested.0 + tested.1, 2100);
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
