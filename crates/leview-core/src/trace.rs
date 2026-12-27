//! Timing events for `xtask bench` and the end-to-end tests.
//!
//! Nothing is recorded unless `LEVIEW_TRACE` names a file. Each event is one JSON line with `t_us`
//! (microseconds since 1970, so events of several processes can be compared), `process`, `pid` and
//! `event`. A thread of its own writes them, so recording never waits for the disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

static TRACE: OnceLock<Trace> = OnceLock::new();

/// Longest wait for the last events when the process ends.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

enum Message {
    Line(String),
    Flush(Sender<()>),
}

struct Trace {
    process: &'static str,
    sender: Sender<Message>,
}

impl Trace {
    fn new(process: &'static str, writer: impl FnOnce(Receiver<Message>) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || writer(receiver));
        Self { process, sender }
    }

    fn event(&self, name: &str, detail: Option<&str>) {
        let mut line = json!({
            "t_us": now_us(),
            "process": self.process,
            "pid": std::process::id(),
            "event": name,
        });
        if let Some(detail) = detail {
            line["detail"] = Value::from(detail);
        }
        // The writer is gone only if the file could not be opened: there is nowhere to write.
        let _ = self.sender.send(Message::Line(format!("{line}\n")));
    }

    fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self.sender.send(Message::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(FLUSH_TIMEOUT);
        }
    }
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as u64)
}

fn write_lines(receiver: Receiver<Message>, mut output: impl Write) {
    for message in receiver {
        match message {
            // One write per line, so lines of several processes do not mix.
            Message::Line(line) => {
                let _ = output.write_all(line.as_bytes());
            }
            Message::Flush(done) => {
                let _ = output.flush();
                let _ = done.send(());
            }
        }
    }
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

fn write_to_file(receiver: Receiver<Message>, path: &Path) {
    if let Ok(file) = open(path) {
        write_lines(receiver, file);
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("LEVIEW_TRACE")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// The file of the events, if they are recorded, for a process that cannot open it.
pub fn file() -> Option<File> {
    open(&path()?).ok()
}

/// Starts recording in a file that another process opened with `file`.
pub fn init_in(process: &'static str, file: File) {
    TRACE.get_or_init(|| Trace::new(process, move |receiver| write_lines(receiver, file)));
}

/// Starts recording if `LEVIEW_TRACE` is set. `process` names this process in its events.
pub fn init(process: &'static str) {
    if let Some(path) = path() {
        TRACE.get_or_init(|| Trace::new(process, move |receiver| write_to_file(receiver, &path)));
    }
}

/// Records that something happened now.
pub fn event(name: &str) {
    if let Some(trace) = TRACE.get() {
        trace.event(name, None);
    }
}

/// Records an event with a number that `xtask bench` reads.
pub fn count(name: &str, number: u64) {
    if let Some(trace) = TRACE.get() {
        trace.event(name, Some(&number.to_string()));
    }
}

/// Records a failure with its technical text, which is never shown to the user.
pub fn failure(name: &str, error: &dyn std::fmt::Display) {
    if let Some(trace) = TRACE.get() {
        trace.event(name, Some(&error.to_string()));
    }
}

/// Waits until the events recorded so far are written. Call it before the process ends.
pub fn flush() {
    if let Some(trace) = TRACE.get() {
        trace.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_events(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn events_are_one_json_line_each_in_order() {
        let path = std::env::temp_dir().join(format!("leview-trace-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let target = path.clone();
        let trace = Trace::new("ui", move |receiver| write_to_file(receiver, &target));

        trace.event("process_start", None);
        trace.event("open_failed", Some("line one\nline \"two\""));
        trace.flush();

        let events = read_events(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["event"], "process_start");
        assert_eq!(events[0]["process"], "ui");
        assert_eq!(events[0]["pid"], std::process::id());
        assert_eq!(events[1]["detail"], "line one\nline \"two\"");
        assert!(events[0]["t_us"].as_u64().unwrap() <= events[1]["t_us"].as_u64().unwrap());
    }

    #[test]
    fn a_file_that_cannot_be_opened_does_not_block_the_process() {
        let trace = Trace::new("ui", |receiver| {
            write_to_file(receiver, Path::new("Z:\\no such folder\\trace.jsonl"));
        });
        trace.event("process_start", None);
        trace.flush();
    }
}
