//! Printing with real workers. It is a single test, because it looks for the processes that it started itself. Everything goes
//! to files of new temporary folders, with "Microsoft Print to PDF", and nothing to any other printer.
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::fs;
use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::printing::{Answer, News, Order, Printers, Teller, Trial, WindowsPrinters};
use common::saving::follow;
use common::workers::Picture;
use common::{STAGE, fixture, names, wait, worker};
use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use leview_core::edit::{Affine, EditDoc, Kind, Object, Pixelate, Text};
use leview_core::print::{Fit, Options, Reason};
use leview_win::print::documents;
use leview_win::process::{children, freeze};
use leview_win::recycle::TrialFolder;
use leview_win::sandbox::is_confined;

const PRINTER: &str = "Microsoft Print to PDF";
const LIMIT: Duration = Duration::from_secs(60);

fn printers(trial: Trial) -> WindowsPrinters {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_leview"));
    WindowsPrinters::with(program, Some(trial), Duration::from_secs(20))
}

fn answer<T>(mut answer: Answer<T>) -> Result<T, Reason> {
    let start = Instant::now();
    loop {
        if let Some(result) = answer.try_recv().unwrap() {
            return result;
        }
        assert!(start.elapsed() < LIMIT, "it does not answer");
        sleep(Duration::from_millis(10));
    }
}

/// Nobody looks at what it says.
fn nobody() -> Teller {
    unbounded().0
}

/// No other job of this computer has it.
fn title() -> String {
    format!("Leview: a test {}", std::process::id())
}

/// The numbers of the jobs that the printer still has of this test.
fn jobs() -> Vec<u32> {
    documents(PRINTER)
        .unwrap()
        .into_iter()
        .filter(|(_, document)| *document == title())
        .map(|(number, _)| number)
        .collect()
}

#[track_caller]
fn wait_for_no_jobs() {
    let start = Instant::now();
    while !jobs().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "{:?}", jobs());
        sleep(Duration::from_millis(50));
    }
}

/// A turned picture with a text and a hidden area.
fn order(picture: &Arc<Picture>, copies: u16) -> Order {
    let mut edit = EditDoc::default();
    edit.geometry.turn(1);
    let back = edit.geometry.result(picture.size).affine.inverse();
    let object = |id, at, kind| Object {
        id,
        placement: Affine::shift(at).then(&back),
        kind,
    };
    let text = Text {
        content: "Hola, papel".to_owned(),
        font: "Segoe UI".to_owned(),
        size: 90,
        is_bold: true,
        is_italic: false,
        colour: 0xFFFFFF,
        width: None,
        extent: [500.0, 120.0],
    };
    let area = Pixelate {
        ends: [[0.0; 2], [400.0, 300.0]],
        strength: 10,
        seed: 5,
    };
    edit.objects = vec![
        object(1, [40.0, 300.0], Kind::Text(text)),
        object(2, [60.0, 500.0], Kind::Pixelate(area)),
    ];
    Order {
        picture: picture.clone(),
        edit,
        density: [96.0; 2],
        printer: PRINTER.to_owned(),
        options: Options {
            copies,
            is_landscape: false,
        },
        fit: Fit::Page,
        title: title(),
        window: None,
    }
}

/// Windows writes it a little later. Until then it is not opened.
fn wait_for_document(path: &Path) {
    let start = Instant::now();
    while path.metadata().map_or(0, |file| file.len()) == 0
        || !fs::read(path).is_ok_and(|bytes| bytes.starts_with(b"%PDF-"))
    {
        assert!(start.elapsed() < LIMIT, "there is no document");
        sleep(Duration::from_millis(50));
    }
}

/// How many documents of the folder have something in them.
fn written(folder: &TrialFolder) -> usize {
    let files = names(folder.path()).into_iter();
    let length = |name: &String| {
        folder
            .path()
            .join(name)
            .metadata()
            .map_or(0, |file| file.len())
    };
    files.filter(|name| length(name) > 0).count()
}

/// The processes that this one has started.
struct Processes(Vec<u32>);

impl Processes {
    fn now() -> Vec<u32> {
        children(std::process::id()).unwrap()
    }

    fn new_one(&self) -> u32 {
        let start = Instant::now();
        loop {
            let now = Self::now();
            if let Some(process) = now.into_iter().find(|process| !self.0.contains(process)) {
                return process;
            }
            assert!(start.elapsed() < LIMIT, "no process");
        }
    }

    #[track_caller]
    fn are_as_before(&self) {
        let start = Instant::now();
        while Self::now() != self.0 {
            assert!(start.elapsed() < Duration::from_secs(10), "one goes on");
            sleep(Duration::from_millis(10));
        }
    }
}

fn next(said: &mut UnboundedReceiver<News>) -> News {
    common::next(said).unwrap()
}

#[test]
fn a_printer_that_fails_takes_only_its_job() {
    // From here on, every job has a driver that writes in the standard output.
    // SAFETY: only this thread and those of the workers use it, and Windows allows that.
    unsafe { std::env::set_var("LEVIEW_TRIAL_NOISE", "1") };
    let none = printers(Trial::None);
    assert_eq!(answer(none.list()), Ok(Vec::new()));

    let folder = TrialFolder::new("printing").unwrap();
    let printers = printers(Trial::Folder(folder.path().to_owned()));
    let all = answer(printers.list()).unwrap();
    if all.is_empty() {
        eprintln!("this computer has no {PRINTER}");
        return;
    }
    assert_eq!(all.len(), 1);
    let picture = {
        let worker = worker();
        wait(worker.open(fixture("chart.png"), STAGE)).unwrap();
        let picture = wait(worker.picture(None)).unwrap();
        // As in the program: in memory that no other process has written.
        Arc::new(picture.keep().unwrap().0)
    };
    let before = Processes(Processes::now());
    let details = answer(printers.describe(PRINTER.to_owned())).unwrap();
    assert!(!details.pages[0].is_landscape() && details.pages[1].is_landscape());
    let missing = printers.describe("Leview, a printer that nobody has".to_owned());
    assert_eq!(answer(missing), Err(Reason::Gone));
    before.are_as_before();

    // FR-19/AC-2: with its edits, to a file.
    let (_follower, mut progress, followed) = follow();
    // Its window is gone, and this printer has nothing to ask.
    let order_without_window = Order {
        window: NonZeroIsize::new(1),
        ..order(&picture, 1)
    };
    let printed = printers.print(order_without_window, followed, nobody());
    assert!(!is_confined(before.new_one()).unwrap());
    answer(printed).unwrap();
    let told: Vec<_> = std::iter::from_fn(|| progress.try_recv().ok()).collect();
    assert!(told.is_sorted() && told.last() == Some(&100), "{told:?}");
    before.are_as_before();
    wait_for_document(&folder.path().join("1.pdf"));

    // Windows says why it cannot write it.
    let nowhere = self::printers(Trial::Folder(folder.path().join("not here")));
    let (_follower, _, followed) = follow();
    let printed = nowhere.print(order(&picture, 1), followed, nobody());
    assert_eq!(answer(printed), Err(Reason::NoFolder));

    // Its process ends in the middle, as when the driver fails.
    let (_follower, mut progress, followed) = follow();
    let printed = printers.print(order(&picture, 40), followed, nobody());
    let process = before.new_one();
    common::next(&mut progress).unwrap();
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
    assert_eq!(answer(printed), Err(Reason::Crashed));
    wait_for_no_jobs();

    // It never answers, and the user cancels.
    let (follower, mut progress, followed) = follow();
    let printed = printers.print(order(&picture, 40), followed, nobody());
    let process = before.new_one();
    common::next(&mut progress).unwrap();
    freeze(process).unwrap();
    let start = Instant::now();
    follower.cancel();
    assert_eq!(answer(printed), Err(Reason::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(10));
    before.are_as_before();
    wait_for_no_jobs();

    // One that waits says so, and can be cancelled while the first one goes on.
    let (first_follower, mut progress, followed) = follow();
    let first = printers.print(order(&picture, 40), followed, nobody());
    common::next(&mut progress).unwrap();
    let (follower, _, followed) = follow();
    let (teller, mut said) = unbounded();
    let second = printers.print(order(&picture, 1), followed, teller);
    assert_eq!(next(&mut said), News::Queued(true));
    follower.cancel();
    assert_eq!(answer(second), Err(Reason::Cancelled));
    assert_eq!(Processes::now().len(), before.0.len() + 1);
    // One that answers stops by itself, sooner than it would be ended.
    let start = Instant::now();
    first_follower.cancel();
    assert_eq!(answer(first), Err(Reason::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(2));
    before.are_as_before();

    // After all that, the printer works, also for two at the same time.
    sleep(Duration::from_secs(1));
    assert_eq!(written(&folder), 1, "{:?}", names(folder.path()));
    let other = TrialFolder::new("printing-other").unwrap();
    let others = self::printers(Trial::Folder(other.path().to_owned()));
    let jobs = [&printers, &others].map(|printers| {
        let (follower, _, followed) = follow();
        let printed = printers.print(order(&picture, 1), followed, nobody());
        (follower, printed)
    });
    for (_follower, printed) in jobs {
        answer(printed).unwrap();
    }
    wait_for_document(&other.path().join("1.pdf"));
    let start = Instant::now();
    while written(&folder) < 2 {
        assert!(start.elapsed() < LIMIT, "it is lost");
        sleep(Duration::from_millis(50));
    }

    // A printer that does not say how it is.
    let program = PathBuf::from(env!("CARGO_BIN_EXE_leview"));
    let hasty = WindowsPrinters::with(program, None, Duration::from_secs(1));
    let mut result = Ok(());
    // It may answer before it is stopped.
    for _ in 0..10 {
        let details = hasty.describe(PRINTER.to_owned());
        let _ = freeze(before.new_one());
        result = answer(details).map(|_| ());
        if result.is_err() {
            break;
        }
        before.are_as_before();
    }
    assert_eq!(result, Err(Reason::Silent));
    before.are_as_before();
    // Nobody waits for one that is not looked at any more.
    drop(hasty.describe(PRINTER.to_owned()));
    before.are_as_before();
    wait_for_no_jobs();
}
