//! An image worker that nobody needs, apart from the other tests because it looks at the processes of this one.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::{open, sample, wait, worker};
use leview_win::process::children;

#[test]
fn a_worker_of_songs_ends_when_nobody_needs_it_and_starts_again() {
    let count = || children(std::process::id()).unwrap().len();
    let read = |worker: &common::workers::ImageWorker| {
        let song = wait(worker.song(sample("audio", "mp3.mp3"), None)).unwrap();
        assert_eq!(song.info.title.as_deref(), Some("Marea baja"));
    };
    let songs = worker();
    read(&songs);
    // This one has an image open, which may still be enlarged.
    let images = worker();
    open(&images, "sample.png").unwrap();
    assert_eq!(count(), 2);

    let start = Instant::now();
    while count() == 2 {
        assert!(start.elapsed() < Duration::from_secs(60), "it does not end");
        thread::sleep(Duration::from_millis(200));
    }
    assert!(
        start.elapsed() > Duration::from_secs(25),
        "it ends too soon"
    );
    thread::sleep(Duration::from_secs(5));
    assert_eq!(count(), 1);
    wait(images.render([0, 0, 10, 10], [10, 10])).unwrap();
    read(&songs);
    assert_eq!(count(), 2);
}
