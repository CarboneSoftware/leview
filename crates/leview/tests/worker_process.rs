//! What happens to the process of a worker. It is a single test, because it looks for the processes that it
//! started itself.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use common::{Media, STAGE, fixture, next_frame, open, sample, wait, worker};
use leview_core::ErrorKind;
use leview_core::ipc::MediaEvent;
use leview_win::process;

/// Waits until this many workers are running, and returns them.
fn workers(count: usize) -> Vec<u32> {
    let start = Instant::now();
    loop {
        let workers = process::children(std::process::id()).unwrap();
        if workers.len() == count {
            return workers;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{} workers and not {count}",
            workers.len()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn end(process: u32) {
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
}

#[test]
fn a_worker_reserves_little_is_replaced_and_ends_with_its_window() {
    let worker = worker();
    let first = workers(1)[0];

    // The header says 17 GB of pixels, which are never reserved (P02/AC-4).
    let error = open(&worker, "too-large.png").err().unwrap();
    assert_eq!(error.kind, ErrorKind::TooLarge);
    let peak = process::memory(first).unwrap().peak;
    assert!(peak < 64 << 20, "it reserved {} MB", peak >> 20);

    // Another program ends it while its image is on screen (P02/AC-3).
    open(&worker, "sample.png").unwrap();
    end(first);
    workers(0);
    let drawn = wait(worker.render([0, 0, 640, 400], [320, 200])).unwrap();
    assert_eq!(drawn.size, [320, 200]);
    let second = workers(1)[0];
    assert_ne!(first, second);

    // An animation of 500 frames takes the same after the first ones as after several rounds (P04/AC-5).
    open(&worker, "many-frames.gif").unwrap();
    let mut frames = worker.animate(STAGE);
    let mut memory_after = |count| {
        for _ in 0..count {
            next_frame(&mut frames).unwrap();
        }
        process::memory(second).unwrap().private
    };
    let (few, many) = (memory_after(50), memory_after(1_500));
    assert!(many < few + (8 << 20), "from {few} to {many}");

    // A large picture is freed when a video takes its place (NFR-04), and its worker goes on.
    open(&worker, "photo-12mp.jpg").unwrap();
    let with_picture = process::memory(second).unwrap().private;
    worker.close();
    assert!(wait(worker.render([0, 0, 10, 10], [10, 10])).is_err());
    let without = process::memory(second).unwrap().private;
    assert!(
        without + (30 << 20) < with_picture,
        "from {with_picture} to {without}"
    );
    open(&worker, "sample.png").unwrap();
    assert_eq!(workers(1), [second]);

    // The window closes in the middle of a request (P02/AC-5).
    let pending = worker.open(fixture("photo-12mp.jpg"), STAGE);
    drop(worker);
    workers(0);
    drop(pending);

    // Another program ends the worker of a video, and the other video goes on (P03/AC-4).
    let path = sample("video", "long.mkv");
    let mut first = Media::open(&path);
    let ended = workers(1)[0];
    let mut second = Media::open(&path);
    let both = workers(2);
    for media in [&mut first, &mut second] {
        media.until_event(|event| matches!(event, MediaEvent::FirstFrame).then_some(()));
    }
    end(ended);
    assert_eq!(first.failure().kind, ErrorKind::Damaged);
    let left = workers(1);
    assert!(both.contains(&left[0]) && left[0] != ended);
    second.until_event(|event| match event {
        MediaEvent::Time { ms } => (*ms >= 2_000).then_some(()),
        _ => None,
    });
    drop(second);
    workers(0);
}
