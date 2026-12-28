//! What COM does to open files from File Explorer: it starts Leview and expects it to take them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

use std::path::PathBuf;
use std::process::{Command, id};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

/// P07/AC-6.
#[test]
fn it_ends_by_itself_if_no_files_come() {
    let folder: PathBuf = env::temp_dir().join(format!("leview-embedding-{}", id()));
    fs::create_dir_all(&folder).unwrap();
    let trace = folder.join("trace.jsonl");
    let mut leview = Command::new(env!("CARGO_BIN_EXE_leview"))
        .arg("-Embedding")
        .env("LEVIEW_DATA_DIR", folder.join("data"))
        .env("LEVIEW_TRACE", &trace)
        .spawn()
        .unwrap();
    // An antivirus may keep a new program some seconds before it starts.
    let start = Instant::now();
    let status = loop {
        if let Some(status) = leview.try_wait().unwrap() {
            break Some(status);
        }
        if start.elapsed() > Duration::from_secs(10) {
            leview.kill().unwrap();
            leview.wait().unwrap();
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let events = fs::read_to_string(&trace).unwrap_or_default();
    fs::remove_dir_all(&folder).unwrap();
    assert!(
        status.expect("it does not end in 10 seconds").success(),
        "{events}"
    );
    let place = |event: &str| events.find(event).unwrap_or_else(|| panic!("{events}"));
    assert!(place("identified") < place("nothing_to_open"), "{events}");
    assert!(!events.contains("window_visible"), "{events}");
}
