//! The worker that waits for the next image. The one with real processes is a single test, because it looks for those that
//! it started itself.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::open;
use common::workers::{ImageWorker, Spare};
use leview_win::process::{self, children};
use leview_win::sandbox::{Sandbox, Trial, is_confined};

#[test]
fn there_is_one_at_most_and_each_is_given_once() {
    let made = Arc::new(AtomicU32::new(0));
    let count = made.clone();
    let spare = Spare::new(move || count.fetch_add(1, Ordering::Relaxed));
    assert!(spare.take().is_none(), "nobody wants one");
    spare.keep(true);
    spare.keep(true);
    assert_eq!(made.load(Ordering::Relaxed), 1);

    let first = spare.take().unwrap();
    let second = spare.take().unwrap();
    assert_eq!((first, second), (0, 1));
    assert_eq!(made.load(Ordering::Relaxed), 3, "another one waits");

    spare.keep(false);
    assert!(spare.take().is_none());
    assert_eq!(made.load(Ordering::Relaxed), 3);
    spare.keep(true);
    assert_eq!(spare.take().unwrap(), 3);
}

/// Waits until this many processes are running, and gives them with the time that it took.
#[track_caller]
fn workers(count: usize) -> (Vec<u32>, Duration) {
    let start = Instant::now();
    loop {
        let workers = children(std::process::id()).unwrap();
        let running: Vec<_> = workers
            .into_iter()
            .filter(|worker| process::is_running(*worker))
            .collect();
        if running.len() == count {
            return (running, start.elapsed());
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{running:?} and not {count} workers",
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn end(process: u32) {
    // Windows lists it before it has finished to start it, and one that ends then is started again at once.
    thread::sleep(Duration::from_millis(300));
    let ended = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
}

#[test]
fn a_spare_opens_the_next_image_also_if_its_process_has_ended() {
    let trial = Trial::of(env!("CARGO_BIN_EXE_leview").as_ref()).unwrap();
    let program = trial.program().to_owned();
    let spare = Spare::new(move || ImageWorker::spare(program.clone(), Sandbox::new(false)));
    spare.keep(true);
    let ready = workers(1).0[0];
    assert!(is_confined(ready).unwrap());

    // The process that waited is the one that opens the image, and another one waits after it.
    let first = spare.take().unwrap();
    open(&first, "sample.png").unwrap();
    let (both, _) = workers(2);
    assert!(both.contains(&ready));
    drop(first);
    let next = workers(1).0[0];
    assert_ne!(next, ready);

    // It is replaced each time later, so that one that always fails does not keep the computer busy.
    end(next);
    workers(0);
    let (again, short) = workers(1);
    assert!(short > Duration::from_millis(1500), "after {short:?}");
    end(again[0]);
    workers(0);
    let (_, long) = workers(1);
    assert!(long > Duration::from_millis(3500), "after {long:?}");

    // Whether or not its end has been noticed.
    end(workers(1).0[0]);
    let taken = spare.take().unwrap();
    open(&taken, "sample.png").unwrap();
    let (both, _) = workers(2);
    end(both[0].max(both[1]));
    end(both[0].min(both[1]));
    workers(0);
    let taken = spare.take().unwrap();
    open(&taken, "photo-12mp.jpg").unwrap();
    drop(taken);

    // Nobody wants it any more, before and after it has a process.
    workers(1);
    spare.keep(false);
    workers(0);
    spare.keep(true);
    spare.keep(false);
    thread::sleep(Duration::from_secs(2));
    workers(0);

    // Nor while its process is being made, which is about a second later.
    for wait in (980..1120).step_by(10) {
        spare.keep(true);
        thread::sleep(Duration::from_millis(wait));
        spare.keep(false);
        thread::sleep(Duration::from_millis(500));
        workers(0);
    }
}
