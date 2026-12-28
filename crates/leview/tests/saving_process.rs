//! What happens to the process of a save. It is a single test, because it looks for the processes that it started itself.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::fs;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::saving::{Order, Saver, Target, follow};
use common::{STAGE, fixture, mark, names, wait, worker};
use leview_core::ErrorKind;
use leview_core::edit::EditDoc;
use leview_core::formats::FormatId;
use leview_core::save::ExportOptions;
use leview_win::process::children;
use leview_win::recycle::TrialFolder;
use leview_win::sandbox::is_confined;
use leview_win::save_file::Place;

/// P11/AC-2, and decision 0002.
#[test]
fn a_save_whose_process_is_ended_leaves_nothing() {
    let folder = TrialFolder::new("saving-process").unwrap();
    let path = folder.path().join("a.jpg");
    fs::copy(fixture("photo-12mp.jpg"), &path).unwrap();
    let before = mark(&path);
    let worker = worker();
    wait(worker.open(path.clone(), STAGE)).unwrap();
    let options = ExportOptions {
        format: FormatId::Png,
        quality: 90,
        width: 4000,
        height: 3000,
    };
    let order = Order {
        picture: Arc::new(wait(worker.picture(None)).unwrap()),
        edit: EditDoc::default(),
        options,
        metadata: wait(worker.export_metadata(options.size(), false)).unwrap(),
    };
    let others = children(std::process::id()).unwrap();
    let the_new_one = || {
        let start = Instant::now();
        loop {
            let now = children(std::process::id()).unwrap();
            if let Some(process) = now.into_iter().find(|process| !others.contains(process)) {
                return process;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no process");
        }
    };

    let (_follower, mut progress, followed) = follow();
    let target = Target {
        path: folder.path().join("b.png"),
        place: Place::Free,
        original: None,
    };
    let pending = worker.exporter().save(order.clone(), target, followed);
    let process = the_new_one();
    assert!(is_confined(process).unwrap(), "it could reach other files");
    while common::next(&mut progress).unwrap() < 20 {}
    assert_eq!(names(folder.path()).len(), 2);
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
    assert_eq!(wait(pending).unwrap_err().kind, ErrorKind::Internal);
    assert_eq!(names(folder.path()), ["a.jpg"]);
    assert_eq!(mark(&path), before);

    // A size that nobody waits for does not go on.
    let pending = worker.exporter().estimate(order);
    the_new_one();
    drop(pending);
    let start = Instant::now();
    while children(std::process::id()).unwrap() != others {
        assert!(start.elapsed() < Duration::from_secs(10), "it goes on");
    }
}
