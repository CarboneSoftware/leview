//! What a photo says of itself, asked of a real worker process. Needs the files of `cargo xtask fixtures`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use common::{fixture, open, sample, wait, worker};
use leview_core::ErrorKind;

#[test]
fn a_photo_says_how_it_was_taken_and_the_open_one_stays() {
    let worker = worker();
    open(&worker, "sample.png").unwrap();
    let photo = wait(worker.metadata(sample("info", "photo.jpg"))).unwrap();
    assert_eq!(photo.fields.capture.camera.as_deref(), Some("Aurora X100"));
    let place = photo.fields.location.unwrap();
    // The camera writes degrees, minutes and seconds.
    assert!((place.latitude() + 40.6512).abs() < 1e-6, "{place:?}");
    assert!((place.longitude() + 71.4087).abs() < 1e-6, "{place:?}");
    assert!(
        photo
            .all
            .list()
            .iter()
            .any(|detail| detail.name == "XMP title")
    );
    assert!(wait(worker.render([0, 0, 640, 400], [64, 40])).is_ok());
}

#[test]
fn a_photo_with_endless_texts_does_not_end_the_worker() {
    let worker = worker();
    let photo = wait(worker.metadata(sample("info", "long-texts.jpg"))).unwrap();
    for detail in photo.all.list() {
        assert!(detail.value.chars().count() <= leview_core::facts::VALUE_LETTERS);
    }
    let missing = fixture("sample.png").with_file_name("nothing.png");
    assert_eq!(
        wait(worker.metadata(missing)).unwrap_err().kind,
        ErrorKind::NotFound
    );
    // What is not an image says nothing, or that it is not one. The next file is read all the same.
    if let Ok(nothing) = wait(worker.metadata(fixture("not-an-image.jpg"))) {
        assert!(nothing.all.list().is_empty());
    }
    assert!(wait(worker.metadata(sample("info", "photo.jpg"))).is_ok());
}
