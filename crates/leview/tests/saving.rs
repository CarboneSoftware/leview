//! Saving with real workers, in new temporary folders and from copies of the files of `cargo xtask fixtures`. It opens
//! no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::media_worker::News;
use common::saving::{Order, Saved, Saver, Target, follow};
use common::workers::Picture;
use common::{Confined, Media, STAGE, fixture, mark, names, next_frame, sample, wait, worker};
use leview_core::ErrorKind;
use leview_core::edit::EditDoc;
use leview_core::formats::FormatId;
use leview_core::ipc::{Attached, ExportMetadata, MediaCommand, MediaEvent, Unseen};
use leview_core::picture::Size;
use leview_core::save::{ExportOptions, OUTPUTS, QUALITY, extension};
use leview_win::recycle::TrialFolder;
use leview_win::save_file::{Place, identify};

/// A copy of a sample, alone in a folder of its own, open in a worker.
struct Original {
    folder: TrialFolder,
    path: PathBuf,
    mark: String,
    worker: Confined,
}

impl Original {
    fn of(sample: &Path, name: &str) -> Self {
        let folder = TrialFolder::new("saving").unwrap();
        let path = folder.path().join(name);
        fs::copy(sample, &path).unwrap();
        let worker = worker();
        // A video is for another worker.
        if name.ends_with(".mkv") {
            assert!(wait(worker.open(path.clone(), STAGE)).is_err());
        } else {
            wait(worker.open(path.clone(), STAGE)).unwrap();
        }
        Self {
            folder,
            mark: mark(&path),
            path,
            worker,
        }
    }

    fn order(&self, format: FormatId, size: Size) -> Order {
        Order {
            picture: Arc::new(wait(self.worker.picture(None)).unwrap()),
            edit: EditDoc::default(),
            options: options(format, size),
            metadata: wait(self.worker.export_metadata(size, false)).unwrap(),
        }
    }

    /// A copy with this name, which nothing has.
    fn target(&self, name: &str) -> Target {
        Target {
            path: self.folder.path().join(name),
            place: Place::Free,
            original: identify(&self.path).unwrap(),
        }
    }

    fn save(&self, order: &Order, target: &Target) -> Result<Saved, ErrorKind> {
        let (_follower, _, followed) = follow();
        let saved = self
            .worker
            .exporter()
            .save(order.clone(), target.clone(), followed);
        wait(saved).map_err(|error| error.kind)
    }

    /// The original is as it was, and only these others are beside it.
    #[track_caller]
    fn is_intact_with(&self, others: &[&str]) {
        assert_eq!(mark(&self.path), self.mark);
        let mut expected = others.to_vec();
        expected.push(self.path.file_name().unwrap().to_str().unwrap());
        expected.sort_unstable();
        assert_eq!(names(self.folder.path()), expected);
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

/// FR-18/AC-1 and P11/AC-1.
#[test]
fn a_photo_is_saved_smaller_in_every_format() {
    let original = Original::of(&sample("info", "preview.jpg"), "IMG_2043.jpg");
    let before = wait(original.worker.metadata(original.path.clone())).unwrap();
    assert!(before.fields.location.is_some() && before.fields.capture.camera.is_some());
    let mut saved = Vec::new();
    for format in OUTPUTS {
        let size = [320, 200];
        let order = original.order(format, size);
        let name = format!("IMG_2043 (320).{}", extension(format, "jpg"));
        let target = original.target(&name);
        assert_eq!(original.save(&order, &target), Ok(Saved::DONE));

        // As large as it was said.
        let estimated = wait(original.worker.exporter().estimate(order)).unwrap();
        assert_eq!(target.path.metadata().unwrap().len(), estimated, "{name}");

        let opened = wait(original.worker.open(target.path.clone(), STAGE)).unwrap();
        assert_eq!(opened.info.format, format);
        assert_eq!([opened.info.width, opened.info.height], size);
        let after = wait(original.worker.metadata(target.path.clone())).unwrap();
        if format != FormatId::Bmp {
            assert_eq!(after.fields, before.fields, "{name}");
        }
        // Without the picture of the camera, nor any other one.
        let bytes = fs::read(&target.path).unwrap();
        let starts = bytes.windows(3).filter(|part| *part == b"\xFF\xD8\xFF");
        assert_eq!(starts.count(), usize::from(format == FormatId::Jpeg));
        wait(original.worker.open(original.path.clone(), STAGE)).unwrap();
        saved.push(name);
    }
    let saved: Vec<_> = saved.iter().map(String::as_str).collect();
    original.is_intact_with(&saved);
}

/// FR-18/AC-3 and AC-7.
#[test]
fn the_original_is_replaced_under_its_own_name() {
    let original = Original::of(&fixture("transparent.png"), "leaf.png");
    let known = identify(&original.path).unwrap().unwrap();
    let order = original.order(FormatId::Png, [64, 40]);
    let replace = |place| Target {
        path: original.path.clone(),
        place,
        original: None,
    };
    // It is only replaced if the user has said so of this file.
    let saved = original.save(&order, &replace(Place::Free));
    assert_eq!(saved, Ok(Saved::Taken(known)));
    original.is_intact_with(&[]);
    let saved = original.save(&order, &replace(Place::Over(known)));
    assert_eq!(saved, Ok(Saved::DONE));
    assert_eq!(names(original.folder.path()), ["leaf.png"]);
    let opened = wait(original.worker.open(original.path.clone(), STAGE)).unwrap();
    assert_eq!([opened.info.width, opened.info.height], [64, 40]);
    assert!(opened.info.has_alpha);

    // What is behind a leaf that is saved as JPEG is white.
    let original = Original::of(&fixture("transparent.png"), "leaf.png");
    let clear = wait(original.worker.whole()).unwrap();
    let order = original.order(FormatId::Jpeg, clear.size);
    let target = original.target("leaf.jpg");
    assert_eq!(original.save(&order, &target), Ok(Saved::DONE));
    wait(original.worker.open(target.path, STAGE)).unwrap();
    let white = wait(original.worker.whole()).unwrap();
    let mut seen = 0;
    for (clear, white) in clear.bytes.chunks(4).zip(white.bytes.chunks(4)) {
        if clear[3] == 0 {
            seen += 1;
            assert!(white.iter().all(|value| *value > 225), "{white:?}");
        }
    }
    assert!(seen > 0);
    original.is_intact_with(&["leaf.jpg"]);
}

/// BR-01: only "Replace original" writes over it.
#[test]
fn a_copy_never_takes_the_place_of_its_original() {
    let original = Original::of(&fixture("sample.jpg"), "Photo.jpg");
    let order = original.order(FormatId::Jpeg, [64, 40]);
    let known = identify(&original.path).unwrap().unwrap();
    for name in ["Photo.jpg", "PHOTO.JPG", ".\\photo.jpg"] {
        for place in [Place::Free, Place::Over(known)] {
            let target = Target {
                place,
                ..original.target(name)
            };
            assert_eq!(original.save(&order, &target), Ok(Saved::IsOriginal));
        }
    }
    original.is_intact_with(&[]);
}

/// FR-18/AC-2.
#[test]
fn a_file_that_is_there_is_told_before_it_is_overwritten() {
    let original = Original::of(&fixture("sample.jpg"), "a.jpg");
    let order = original.order(FormatId::Jpeg, [64, 40]);
    let target = original.target("b.jpg");
    fs::write(&target.path, "of another program").unwrap();
    let there = wait(original.worker.exporter().look(target.path.clone())).unwrap();
    let there = there.unwrap();
    assert_eq!(original.save(&order, &target), Ok(Saved::Taken(there)));
    assert_eq!(fs::read(&target.path).unwrap(), b"of another program");
    let over = Target {
        place: Place::Over(there),
        ..target
    };
    assert_eq!(original.save(&order, &over), Ok(Saved::DONE));
    let opened = wait(original.worker.open(over.path, STAGE)).unwrap();
    assert_eq!(opened.info.width, 64);
    original.is_intact_with(&["b.jpg"]);
}

/// FR-18/AC-8. A full drive is in the tests of the encoders, with a file that says it.
#[test]
fn a_save_that_fails_changes_nothing() {
    let original = Original::of(&fixture("sample.jpg"), "a.jpg");
    let order = original.order(FormatId::Jpeg, [64, 40]);
    let missing = original.target("none\\b.jpg");
    assert_eq!(original.save(&order, &missing), Err(ErrorKind::NotFound));

    let lock = fs::OpenOptions::new()
        .read(true)
        // Others can only read it.
        .share_mode(1)
        .open(&original.path)
        .unwrap();
    let replace = Target {
        path: original.path.clone(),
        place: Place::Over(identify(&original.path).unwrap().unwrap()),
        original: None,
    };
    assert_eq!(original.save(&order, &replace), Err(ErrorKind::InUse));
    drop(lock);

    // The worker fails after the file has been created.
    let impossible = Order {
        options: options(FormatId::Webp, [20_000, 10]),
        ..order.clone()
    };
    let target = original.target("b.webp");
    assert_eq!(
        original.save(&impossible, &target),
        Err(ErrorKind::TooLarge)
    );
    original.is_intact_with(&[]);
}

/// P11/AC-2.
#[test]
fn a_save_that_is_cancelled_leaves_nothing() {
    let original = Original::of(&fixture("photo-12mp.jpg"), "a.jpg");
    let order = original.order(FormatId::Png, [4000, 3000]);
    for target in [
        original.target("b.png"),
        Target {
            path: original.path.clone(),
            place: Place::Over(identify(&original.path).unwrap().unwrap()),
            original: None,
        },
    ] {
        let (follower, mut progress, followed) = follow();
        let pending = original
            .worker
            .exporter()
            .save(order.clone(), target, followed);
        // It has already written something.
        while common::next(&mut progress).unwrap() < 20 {}
        assert_eq!(names(original.folder.path()).len(), 2);
        follower.cancel();
        assert_eq!(wait(pending), Ok(Saved::Cancelled));
        original.is_intact_with(&[]);
    }

    // It is also cancelled if nobody follows it any more.
    let (follower, _, followed) = follow();
    drop(follower);
    let saved = original
        .worker
        .exporter()
        .save(order, original.target("b.png"), followed);
    assert_eq!(wait(saved), Ok(Saved::Cancelled));
    original.is_intact_with(&[]);
}

/// P11/AC-3.
#[test]
fn the_frame_that_is_shown_is_the_one_that_is_saved() {
    for name in ["animated.gif", "animated.png", "animated.webp"] {
        let original = Original::of(&fixture(name), name);
        let mut frames = original.worker.animate(STAGE);
        let mut shown = next_frame(&mut frames).unwrap();
        while shown.index < 3 {
            shown = next_frame(&mut frames).unwrap();
        }
        let picture = wait(original.worker.picture(Some(shown.index))).unwrap();
        let bytes = picture.section.copy(picture.size).unwrap();
        let first = wait(original.worker.picture(None)).unwrap();
        assert!(bytes != first.section.copy(first.size).unwrap(), "{name}");
        let [width, _] = picture.size.map(|side| side as usize * 4);
        let bordered = shown.pixels.bytes[width + 8..].chunks(width + 8);
        for (row, bordered) in bytes.chunks(width).zip(bordered) {
            assert!(*row == bordered[4..width + 4], "{name}");
        }
        assert!(wait(original.worker.picture(Some(900))).is_err());
        // The animation goes on.
        drop(shown);
        assert!(next_frame(&mut frames).is_some());
    }
}

/// The original may go away while the user is thinking.
#[test]
fn a_picture_that_is_open_can_be_saved_without_its_file() {
    let original = Original::of(&sample("info", "photo.jpg"), "a.jpg");
    fs::remove_file(&original.path).unwrap();
    let order = original.order(FormatId::Jpeg, [640, 400]);
    assert!(!order.metadata.exif.is_empty());
    let target = original.target("b.jpg");
    assert_eq!(original.save(&order, &target), Ok(Saved::DONE));
    assert_eq!(names(original.folder.path()), ["b.jpg"]);
}

/// FR-18/AC-7: the first picture of this one covers everything, and the second one has a hole.
#[test]
fn a_frame_says_whether_it_is_transparent() {
    let original = Original::of(&fixture("appears.gif"), "a.gif");
    let opened = wait(original.worker.open(original.path.clone(), STAGE)).unwrap();
    assert!(!opened.info.has_alpha && opened.info.animated);
    for (frame, has_alpha) in [(None, false), (Some(0), false), (Some(1), true)] {
        let picture = wait(original.worker.picture(frame)).unwrap();
        assert_eq!(picture.has_alpha, has_alpha, "{frame:?}");
    }
    let clear = Original::of(&fixture("transparent.png"), "a.png");
    assert!(wait(clear.worker.picture(None)).unwrap().has_alpha);
}

#[test]
fn what_a_file_has_besides_its_picture_is_known_when_it_opens() {
    let worker = worker();
    let info = |path: PathBuf| wait(worker.open(path, STAGE)).unwrap().info;
    for (name, attached) in [
        ("motion.jpg", vec![Attached::Video]),
        ("gain-map.jpg", vec![Attached::Hdr]),
        ("depth.jpg", vec![Attached::Depth]),
        ("second-preview.jpg", vec![]),
        ("preview.jpg", vec![]),
        ("photo.jpg", vec![]),
    ] {
        let info = info(sample("info", name));
        assert_eq!((info.attached, info.unseen), (attached, vec![]), "{name}");
    }
    let layers = info(sample("info", "layers.tif"));
    assert_eq!(layers.unseen, [Unseen::Layers]);
    // The real files of phones and cameras are normal ones.
    for name in ["phone.heic", "photo.avif", "progressive.jpg", "sample.jpg"] {
        assert_eq!(info(fixture(name)).attached, [], "{name}");
    }
}

/// The new file is only its picture.
#[test]
fn a_video_or_the_light_of_a_photo_do_not_go_with_it() {
    for name in ["motion.jpg", "gain-map.jpg"] {
        let original = Original::of(&sample("info", name), "a.jpg");
        let order = original.order(FormatId::Jpeg, [640, 400]);
        let target = original.target("b.jpg");
        assert_eq!(original.save(&order, &target), Ok(Saved::DONE));
        let bytes = fs::read(&target.path).unwrap();
        for part in [&b"ftyp"[..], b"hdr-gain-map/1.0/\" hdrgm:", b"MotionPhoto="] {
            assert!(
                !bytes.windows(part.len()).any(|other| other == part),
                "{name}"
            );
        }
        let saved = wait(original.worker.open(target.path, STAGE)).unwrap();
        assert_eq!(saved.info.attached, []);
        original.is_intact_with(&["b.jpg"]);
    }
}

/// A video on screen at that second, which does not move.
fn film_at(path: &Path, second: u64) -> Media {
    let mut media = Media::open(path);
    media.until_event(|event| matches!(event, MediaEvent::FirstFrame).then_some(()));
    media.send(MediaCommand::Pause);
    let (ms, exact) = (second * 1000, true);
    media.send(MediaCommand::Seek { ms, exact });
    media.until(|news| matches!(news, News::Arrived).then_some(()));
    media
}

fn frame_of(media: &mut Media) -> Picture {
    media.send(MediaCommand::SaveFrame);
    let mut frame = None;
    while frame.is_none() {
        match media.next(Duration::from_secs(30)).expect("no news") {
            News::Frame(taken) => frame = Some(taken.unwrap()),
            News::Failed(error) => panic!("it failed: {error}"),
            _ => {}
        }
    }
    frame.unwrap()
}

/// FR-31/AC-1 and P16/AC-4.
#[test]
fn a_frame_is_saved_beside_the_video_and_never_over_another_file() {
    let original = Original::of(&sample("video", "long-90min.mkv"), "Film.mkv");
    let mut media = film_at(&original.path, 2_590);
    let picture = Arc::new(frame_of(&mut media));
    assert_eq!(picture.size, [320, 180]);
    let order = |format| Order {
        picture: picture.clone(),
        edit: EditDoc::default(),
        options: options(format, picture.size),
        metadata: ExportMetadata::default(),
    };
    let taken = original.folder.path().join("Film 43.10.png");
    fs::write(&taken, "of the user").unwrap();
    let exporter = original.worker.exporter();
    let save = |folder: &Path| {
        let name = "Film 43.10".to_owned();
        wait(exporter.save_beside(order(FormatId::Png), folder.to_owned(), name))
    };
    for name in ["Film 43.10 (2).png", "Film 43.10 (3).png"] {
        assert_eq!(
            save(original.folder.path()).unwrap(),
            original.folder.path().join(name)
        );
    }
    assert_eq!(fs::read(&taken).unwrap(), b"of the user");
    let gone = original.folder.path().join("gone");
    assert_eq!(save(&gone).unwrap_err().kind, ErrorKind::NotFound);

    // And as JPEG, with a name of the user.
    let jpeg = original.target("mine.jpg");
    assert_eq!(
        original.save(&order(FormatId::Jpeg), &jpeg),
        Ok(Saved::DONE)
    );
    for name in ["Film 43.10 (2).png", "mine.jpg"] {
        let path = original.folder.path().join(name);
        let opened = wait(original.worker.open(path, STAGE)).unwrap();
        assert_eq!([opened.info.width, opened.info.height], [320, 180]);
        assert!(!opened.info.has_alpha);
        // 43 minutes are 129 pixels of the first bar, and 10 seconds 50 of the second one. There is one more around it.
        let light = |x: usize, y: usize| opened.pixels.bytes[((y + 1) * 322 + x + 1) * 4 + 1];
        for (x, y, is_bar) in [
            (126, 5, true),
            (133, 5, false),
            (47, 17, true),
            (54, 17, false),
        ] {
            assert_eq!(light(x, y) > 150, is_bar, "{name}: {x}, {y}");
        }
    }
    drop(media);
    original.is_intact_with(&[
        "Film 43.10 (2).png",
        "Film 43.10 (3).png",
        "Film 43.10.png",
        "mine.jpg",
    ]);
}

/// It has the size of the video as it is seen.
#[test]
fn a_frame_of_a_turned_video_is_upright() {
    let mut media = film_at(&sample("video", "rotated.mp4"), 1);
    assert_eq!(frame_of(&mut media).size, [640, 360]);
}
