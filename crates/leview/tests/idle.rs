//! An image worker that nobody needs, apart from the other tests because it looks at the processes of this one.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::workers::{ImageWorker, Spare};
use common::{open, sample, wait, worker};
use leview_win::process::children;
use leview_win::sandbox::{Sandbox, Trial};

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
    // Nor does the one that waits for the next image, for as long as that takes.
    let trial = Trial::of(env!("CARGO_BIN_EXE_leview").as_ref()).unwrap();
    let program = trial.program().to_owned();
    let spare = Spare::new(move || ImageWorker::spare(program.clone(), Sandbox::new(false)));
    spare.keep(true);
    thread::sleep(Duration::from_secs(2));
    assert_eq!(count(), 3);

    let start = Instant::now();
    while count() == 3 {
        assert!(start.elapsed() < Duration::from_secs(60), "it does not end");
        thread::sleep(Duration::from_millis(200));
    }
    assert!(
        start.elapsed() > Duration::from_secs(23),
        "it ends too soon"
    );
    thread::sleep(Duration::from_secs(5));
    assert_eq!(count(), 2);
    spare.keep(false);
    while count() == 2 {
        thread::sleep(Duration::from_millis(20));
    }
    wait(images.render([0, 0, 10, 10], [10, 10])).unwrap();
    read(&songs);
    assert_eq!(count(), 2);
}
