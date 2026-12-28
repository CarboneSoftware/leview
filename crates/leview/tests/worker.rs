//! The UI side of the workers with real worker processes. Needs the files of `cargo xtask fixtures`, and
//! opens no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::{fs, thread};

use common::workers::{Frame, Frames, ImageWorker};
use common::{STAGE, fixture, next_frame, open, sample, wait, worker};
use leview_core::ErrorKind;
use leview_core::formats::FormatId;
use leview_core::picture::byte_length;
use leview_win::process;
use leview_win::sandbox::is_confined;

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
fn the_whole_picture_is_given_for_other_programs() {
    let worker = worker();
    let nothing = wait(worker.whole()).err().unwrap();
    assert_eq!(nothing.kind, ErrorKind::Internal, "nothing is open");
    let opened = open(&worker, "photo-12mp.jpg").unwrap();
    let whole = wait(worker.whole()).unwrap();
    // As large as it is, not as on screen.
    assert_eq!(whole.size, [opened.info.width, opened.info.height]);
    assert_eq!(whole.bytes.len(), 4000 * 3000 * 4);

    // Without the edges that a picture on screen has around it.
    let card = open(&worker, "sample.png").unwrap();
    let whole = wait(worker.whole()).unwrap();
    assert_eq!(whole.size, [640, 400]);
    assert_eq!(whole.bytes.len(), 640 * 400 * 4);
    assert_eq!(whole.bytes[..4], [40, 40, 220, 255]);
    let bordered = &card.pixels.bytes[4 * 642..];
    for (row, bordered) in whole.bytes.chunks(4 * 640).zip(bordered.chunks(4 * 642)) {
        assert!(*row == bordered[4..4 * 641]);
    }

    // One that was ready before it was opened, and the first one of those that move.
    worker.prefetch(vec![fixture("transparent.png")], STAGE);
    thread::sleep(Duration::from_secs(1));
    let ready = open(&worker, "transparent.png").unwrap();
    let whole = wait(worker.whole()).unwrap();
    assert_eq!(whole.size, [ready.info.width, ready.info.height]);
    assert!(whole.bytes.chunks(4).any(|pixel| pixel[3] < 255));
    let moving = open(&worker, "animated.gif").unwrap();
    let whole = wait(worker.whole()).unwrap();
    assert_eq!(whole.size, [moving.info.width, moving.info.height]);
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
    let groups: Vec<_> = FILES.chunks(5).map(|names| (names, 100)).collect();
    open_broken(&groups);
}

/// P09/AC-4: 1,000 of each of the formats that came later.
#[test]
fn broken_files_of_the_new_formats_always_have_an_answer() {
    const EACH_FORMAT: u64 = 1000;
    const FORMATS: [&[&str]; 12] = [
        &[
            "sample.heic",
            "rotated.heic",
            "transparent.heic",
            "tiles.heic",
            "deep.heic",
        ],
        &[
            "sample.avif",
            "rotated.avif",
            "transparent.avif",
            "tiles.avif",
            "deep.avif",
        ],
        &["sample.svg", "text.svg", "outside.svg", "sample.svg"],
        &[
            "small.dng",
            "small.dng",
            "small.dng",
            "small.dng",
            "fujifilm.raf",
        ],
        &[
            "sample.jxl",
            "transparent.jxl",
            "rotated.jxl",
            "dice.jxl",
            "ink.jxl",
        ],
        &[
            "sample.jp2",
            "sample.j2k",
            "half-colour.jp2",
            "transparent.jp2",
        ],
        &["sample.tga", "run-length.tga"],
        &["sample.dds", "smooth.dds", "light.dds", "transparent.dds"],
        &["sample.exr"],
        &["sample.hdr"],
        &["sample.qoi", "transparent.qoi"],
        &[
            "sample.ppm",
            "sample.pgm",
            "sample.pbm",
            "deep.ppm",
            "transparent.pam",
        ],
    ];
    let groups = FORMATS.map(|names| {
        assert!(EACH_FORMAT.is_multiple_of(names.len() as u64));
        (names, EACH_FORMAT / names.len() as u64)
    });
    open_broken(&groups);
}

/// Opens that many broken copies of every file, each group in a worker of its own.
fn open_broken(groups: &[(&[&str], u64)]) {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("leview-broken-{}-{count}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    thread::scope(|scope| {
        for (index, &(names, each)) in groups.iter().enumerate() {
            let folder = &folder;
            scope.spawn(move || {
                let worker = worker();
                let start = Instant::now();
                let (mut opened, mut refused) = (0_u64, 0_u64);
                for name in names {
                    let whole = fs::read(fixture(name)).unwrap();
                    // Some formats are known by their names too.
                    let extension = name.rsplit('.').next().unwrap();
                    let path = folder.join(format!("{index}.{extension}"));
                    // A sample that is there twice gives other copies each time.
                    let first = opened + refused;
                    for seed in first..first + each {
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
                println!(
                    "{names:?}: {opened} opened and {refused} refused, {:?}",
                    start.elapsed()
                );
                assert_eq!(opened + refused, each * names.len() as u64);
                assert!(opened > 0 && refused > 0);
            });
        }
    });
    fs::remove_dir_all(folder).unwrap();
}

/// P09/AC-2, with the real worker.
#[test]
fn the_worker_opens_a_file_of_the_user_from_its_sandbox() {
    let worker = worker();
    for name in [
        "photo-12mp.jpg",
        "sample.heic",
        "sample.avif",
        "sample.svg",
        "text.svg",
    ] {
        open(&worker, name).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    // The last one is a text in black, with a font of Windows.
    let drawn = wait(worker.render([0, 0, 320, 120], [320, 120])).unwrap();
    let pixels = drawn.bytes.as_chunks::<4>().0.iter();
    let dark = pixels.filter(|pixel| pixel[0] < 64).count();
    assert!(dark > 500, "{dark}");
    let workers = process::children(std::process::id()).unwrap();
    let confined = workers
        .into_iter()
        .filter(|id| is_confined(*id).is_ok_and(|is_confined| is_confined));
    assert!(confined.count() > 0);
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

/// What a cover of 288 pixels needs in a screen at 150 %.
const COVER: [u32; 2] = [432, 432];

#[test]
fn a_song_gives_its_tags_and_its_cover() {
    let worker = worker();
    let all = ["Marea baja", "Los Faroles", "Costa sur"].map(Some);
    let only_title = [Some("Marea baja"), None, None];
    for (name, texts, has_cover) in [
        ("mp3.mp3", all, true),
        ("aac.m4a", all, true),
        ("alac.m4a", all, true),
        ("flac.flac", all, true),
        ("deep.flac", all, true),
        ("vorbis.ogg", all, true),
        ("opus.opus", all, true),
        ("pcm.aiff", all, true),
        ("adts.aac", all, false),
        ("pcm.wav", all, false),
        ("wma.wma", all, false),
        ("ape.ape", all, false),
        // FFmpeg writes nothing else in it.
        ("little.aifc", only_title, false),
        // Nobody reads the tags of these.
        ("ac3.ac3", [None; 3], false),
        ("dts.dts", [None; 3], false),
        ("wide.amr", [None; 3], false),
        ("flac.mka", [None; 3], false),
    ] {
        let song = wait(worker.song(sample("audio", name), Some(COVER))).unwrap();
        let info = song.info;
        let read = [&info.title, &info.artist, &info.album].map(|text| text.as_deref());
        assert_eq!(read, texts, "{name}");
        assert_eq!(info.cover, has_cover.then_some(COVER), "{name}");
        if let Some(cover) = song.cover {
            assert_eq!(cover.size, COVER, "{name}");
            // Blue, green and red of the first corner of the card, as a JPEG has them.
            let first = &cover.bytes[..3];
            assert!(
                first[2] > 180 && first[0] < 80 && first[1] < 80,
                "{first:?}"
            );
        }
        if let Some(duration) = info.duration_ms {
            assert!((2_800..3_700).contains(&duration), "{name}: {duration} ms");
        }

        // Without tags there is nothing to say, but for how long it is.
        let song = wait(worker.song(sample("audio/plain", name), Some(COVER))).unwrap();
        let info = song.info;
        assert_eq!(
            [info.title, info.artist, info.album],
            [None, None, None],
            "{name}"
        );
        assert!(song.cover.is_none(), "{name}");
    }
    // A row of the queue does not need the cover.
    let song = wait(worker.song(sample("audio", "mp3.mp3"), None)).unwrap();
    assert!(song.cover.is_none() && song.info.title.is_some());
    assert!((2_900..3_100).contains(&song.info.duration_ms.unwrap()));

    let cover = |name| {
        let song = wait(worker.song(sample("audio", name), Some(COVER))).unwrap();
        song.cover.unwrap().size
    };
    assert_eq!(cover("wide-cover.flac"), [432, 216]);
    assert_eq!(cover("large-cover.mp3"), COVER);
}

/// An MP3 with a tag that has a title and this cover.
fn song_with(cover: &[u8]) -> Vec<u8> {
    let synchsafe = |length: usize| [21, 14, 7, 0].map(|bits| (length >> bits & 0x7F) as u8);
    let frame = |name: &[u8], body: &[u8]| [name, &synchsafe(body.len()), &[0, 0], body].concat();
    let picture = [b"\x03image/png\0\x03\0", cover].concat();
    let frames = [frame(b"TIT2", b"\x03Boya"), frame(b"APIC", &picture)].concat();
    let sound = fs::read(sample("audio/plain", "mp3.mp3")).unwrap();
    [
        b"ID3\x04\0\0",
        &synchsafe(frames.len())[..],
        &frames,
        &sound,
    ]
    .concat()
}

#[test]
fn a_cover_that_is_a_trap_is_left_out_and_the_worker_lives() {
    let folder = std::env::temp_dir().join(format!("leview-covers-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let worker = worker();
    let picture = |name: &str| fs::read(fixture(name)).unwrap();
    for (name, cover, is_shown) in [
        ("good", picture("sample.png"), true),
        ("too large", picture("too-large.png"), false),
        ("cut", picture("truncated.jpg"), false),
        ("text", b"not a picture at all".to_vec(), false),
        ("empty", Vec::new(), false),
    ] {
        let path = folder.join(format!("{name}.mp3"));
        fs::write(&path, song_with(&cover)).unwrap();
        let song = wait(worker.song(path, Some(COVER))).unwrap();
        assert_eq!(song.info.title.as_deref(), Some("Boya"), "{name}");
        assert_eq!(song.cover.is_some(), is_shown, "{name}");
    }
    fs::remove_dir_all(folder).unwrap();
    for (folder, name) in [
        ("music-broken", "2 Boya.mp3"),
        ("music-broken", "3 Muelle 9.m4a"),
        ("music-hopeless", "3 Muelle 9.flac"),
    ] {
        // It is an error or a song that says nothing, and never the end of the worker.
        let _ = wait(worker.song(sample(folder, name), Some(COVER)));
    }
    assert!(wait(worker.song(sample("audio", "flac.flac"), None)).is_ok());
}

/// lofty reads each of these frames inside the one before it, without an end.
#[test]
fn chapters_inside_chapters_do_not_leave_the_next_song_without_tags() {
    // Of ID3 2.3: its name, its length, its marks, an empty name and four numbers. The next one is inside.
    const START: usize = 10;
    const FIELDS: usize = 17;
    for (name, depth) in [("CHAP", 20), ("CHAP", 200_000)] {
        let mut frames = Vec::new();
        for level in 0..depth {
            let inside = (depth - level) * (START + FIELDS) - START;
            frames.extend(name.as_bytes());
            frames.extend((inside as u32).to_be_bytes());
            frames.extend([0; 2 + FIELDS]);
        }
        let size = [21, 14, 7, 0].map(|bits| (frames.len() >> bits & 0x7F) as u8);
        let sound = fs::read(sample("audio/plain", "mp3.mp3")).unwrap();
        let song = [b"ID3\x03\0\0", &size[..], &frames, &sound].concat();
        let path = std::env::temp_dir().join(format!("leview-chapters-{}.mp3", std::process::id()));
        fs::write(&path, song).unwrap();

        let worker = worker();
        // It says nothing, or its process ends.
        let read = wait(worker.song(path.clone(), Some(COVER)));
        println!("{depth} {name}: {:?}", read.as_ref().map(|song| &song.info));
        assert!(read.is_ok() || depth > 20);
        let next = wait(worker.song(sample("audio", "mp3.mp3"), Some(COVER))).unwrap();
        assert_eq!(next.info.title.as_deref(), Some("Marea baja"));
        remove(&path);
    }
}

#[test]
fn a_song_leaves_the_open_image_as_it_is() {
    let worker = worker();
    open(&worker, "sample.png").unwrap();
    wait(worker.song(sample("audio", "mp3.mp3"), Some(COVER))).unwrap();
    let part = wait(worker.render([0, 0, 100, 100], [50, 50])).unwrap();
    assert_eq!(part.size, [50, 50]);
}

/// P14/AC-3: with it, a picture is printed at its actual size. Also if it was prepared before.
#[test]
fn a_file_says_how_many_dots_per_inch_it_has() {
    let worker = worker();
    let plate = fixture("plate.jpg");
    let density = |path: &Path| {
        let opened = wait(worker.open(path.to_owned(), STAGE)).unwrap();
        opened.info.density
    };
    assert_eq!(density(&fixture("sample.jpg")), None);
    assert_eq!(density(&plate), Some([30_000; 2]));
    assert_eq!(density(&fixture("sample.png")), None);
    worker.prefetch(vec![plate.clone()], STAGE);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(density(&plate), Some([30_000; 2]));
}
