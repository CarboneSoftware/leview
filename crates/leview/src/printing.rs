//! The UI side of printing: everything that a printer has to be asked or told goes to a print worker, a process that does it
//! once and ends. The program of the maker of the printer works there, so what it breaks is only that.
//!
//! It depends only on `workers` and `saving`, so that `tests/printing.rs` can use it with real workers.

use std::io;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use futures_channel::{mpsc as stream, oneshot};
use leview_core::edit::EditDoc;
use leview_core::ipc::{
    Outcome, PrintAnswer, PrintCommand, PrintEvent, Reply, Request, WidePath, write_message,
};
use leview_core::limits::PRINT_WORKER_BYTES;
use leview_core::print::{Details, Fit, Options, Printer, Reason};
use leview_core::{Error, trace};
use leview_win::process::{Pipes, Worker};
use leview_win::window;
use serde::Deserialize;

use super::saving::{Followed, lend_edits};
use super::workers::{Picture, listen};

/// How often it is looked at whether somebody still waits.
const STEP: Duration = Duration::from_millis(50);
/// How long a printer has to say how it is. One of the network may need some seconds.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long the driver has to stop by itself once nobody wants the job, so that nothing of it stays in the printer.
const TO_STOP: Duration = Duration::from_secs(2);
/// How long it has to let go of what it has once Windows has the job, or the answer is known. The job is safe by then.
const TO_END: Duration = Duration::from_secs(10);
/// How long another process has to take out of the queue what one that ended without a word has left there.
const TO_FORGET: Duration = Duration::from_secs(10);

/// What will be known, or why not.
pub type Answer<T> = oneshot::Receiver<Result<T, Reason>>;

/// What a job says besides how much of it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Whether it waits for the one before it in the same printer.
    Queued(bool),
    /// The printer asks something in a window of this process, or not any more.
    Asking(Option<u32>),
    /// This process has something to ask, and cannot until the user is in Leview or puts its window in front. Or not any more.
    NeedsUser(Option<u32>),
}

pub type Teller = stream::UnboundedSender<News>;

/// What is printed, and how.
pub struct Order {
    /// As it was opened.
    pub picture: Arc<Picture>,
    pub edit: EditDoc,
    /// Dots per inch of the edited picture, across and down.
    pub density: [f64; 2],
    pub printer: String,
    pub options: Options,
    pub fit: Fit,
    /// What Windows calls it while it waits.
    pub title: String,
    /// The window where the user is.
    pub window: Option<NonZeroIsize>,
}

/// What prints. The tests of the interface use another one.
pub trait Printers: Send + Sync {
    fn list(&self) -> Answer<Vec<Printer>>;
    fn describe(&self, printer: String) -> Answer<Details>;
    /// It has ended when Windows has all of it, and not when the paper comes out. Until `news` goes away, something of it may be
    /// left to do.
    fn print(&self, order: Order, followed: Followed, news: Teller) -> Answer<()>;
    /// Puts the window with which the printer asks something in front again, or lets it open if it could not.
    fn bring_forward(&self, process: u32);
}

/// Prints with processes of `program`.
pub struct WindowsPrinters {
    program: PathBuf,
    trial: Option<Trial>,
    patience: Duration,
}

/// What the end-to-end tests have in the place of the printers of the user. Only a debug build knows it.
#[cfg_attr(
    not(debug_assertions),
    allow(dead_code, reason = "nobody makes one there")
)]
pub enum Trial {
    None,
    /// Only the printer that prints to a file, which asks the user for its name as always.
    Ask,
    /// The same one. Everything goes to new files of this folder.
    Folder(PathBuf),
}

impl WindowsPrinters {
    pub fn new(program: PathBuf) -> Self {
        #[cfg(debug_assertions)]
        if let Some(trial) = std::env::var_os("LEVIEW_TRIAL_PRINTER") {
            let trial = match trial.to_str() {
                Some("none") => Trial::None,
                Some("ask") => Trial::Ask,
                _ => Trial::Folder(trial.into()),
            };
            return Self::with(program, Some(trial), PATIENCE);
        }
        Self::with(program, None, PATIENCE)
    }

    /// `patience` is how long a printer has to say how it is.
    pub fn with(program: PathBuf, trial: Option<Trial>, patience: Duration) -> Self {
        Self {
            program,
            trial,
            patience,
        }
    }

    /// Whether somebody could print with it.
    fn is_offered(&self) -> impl Fn(&Printer) -> bool + Send + 'static {
        /// It is in every Windows, and it can print to a file without asking anything.
        const TO_FILE: &str = "Microsoft Print to PDF";
        let (is_trial, is_none) = match self.trial {
            None => (false, false),
            Some(Trial::None) => (true, true),
            Some(Trial::Ask | Trial::Folder(_)) => (true, false),
        };
        move |printer| !is_trial || !is_none && printer.name == TO_FILE
    }

    fn output(&self) -> Option<PathBuf> {
        let Some(Trial::Folder(folder)) = &self.trial else {
            return None;
        };
        (1..100)
            .map(|number| folder.join(format!("{number}.pdf")))
            .find(|path| !path.exists())
    }
}

impl Printers for WindowsPrinters {
    fn list(&self) -> Answer<Vec<Printer>> {
        let is_offered = self.is_offered();
        let (program, patience) = (self.program.clone(), self.patience);
        in_thread(move |is_needless| {
            let mut ask = Asking::start(&program, |_| Ok(PrintCommand::Printers))?;
            match ask.answer(patience, is_needless)? {
                PrintAnswer::Printers(mut printers) => {
                    printers.retain(is_offered);
                    Ok(printers)
                }
                other => refused(other),
            }
        })
    }

    fn describe(&self, printer: String) -> Answer<Details> {
        let (program, patience) = (self.program.clone(), self.patience);
        in_thread(move |is_needless| {
            let mut ask = Asking::start(&program, |_| Ok(PrintCommand::Describe { printer }))?;
            match ask.answer(patience, is_needless)? {
                PrintAnswer::Details(details) => Ok(details),
                other => refused(other),
            }
        })
    }

    fn print(&self, order: Order, followed: Followed, news: Teller) -> Answer<()> {
        let (program, output) = (self.program.clone(), self.output());
        in_thread(move |_| {
            let End { result, left } = send(&program, &order, output, &followed, &news);
            trace::event(match result {
                Ok(()) => "printed",
                Err(_) => "not_printed",
            });
            let Some(left) = left else {
                return result;
            };
            // Whoever listens knows by `news` that it has not ended.
            let clean = move || {
                forget(&program, order.printer, order.title, left);
                drop(news);
            };
            if result == Err(Reason::Cancelled) {
                // Nobody looks at it any more, and the program stays until this answers.
                clean();
            } else {
                // The user has to know at once what has happened.
                let _ = thread::Builder::new()
                    .name("queue of the printer".to_owned())
                    .spawn(clean);
            }
            result
        })
    }

    fn bring_forward(&self, process: u32) {
        window::let_in_front(process);
        // It may be stuck, and then this waits for it.
        let _ = thread::Builder::new()
            .name("window of the printer".to_owned())
            .spawn(move || {
                if let Some(window) = window::windows_of(process).first() {
                    window::bring_to_front(*window);
                }
            });
    }
}

/// Runs what waits for a process in a thread of its own. `work` is told how to know whether nobody waits for it any more.
fn in_thread<T: Send + 'static>(
    work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, Reason> + Send + 'static,
) -> Answer<T> {
    let (sender, answer) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is an error.
    let _ = thread::Builder::new()
        .name("printing".to_owned())
        .spawn(move || {
            let result = work(&|| sender.is_canceled());
            let _ = sender.send(result);
        });
    answer
}

fn failed(error: impl Into<Error>) -> Reason {
    trace::failure("print_failed", &error.into());
    Reason::Other
}

/// Another answer than the one that was asked for.
fn refused<T>(answer: PrintAnswer) -> Result<T, Reason> {
    Err(match answer {
        PrintAnswer::Refused(reason) => reason,
        _ => Reason::Other,
    })
}

/// A line of the worker.
#[derive(Deserialize)]
#[serde(untagged)]
enum Message {
    Event(PrintEvent),
    Reply(Reply<PrintAnswer>),
}

/// What has been heard in a step.
enum Heard {
    Nothing,
    Event(PrintEvent),
    Answer(PrintAnswer),
    /// Its process has ended.
    End,
}

/// A worker that has been asked for something. It ends with this.
struct Asking {
    worker: Option<Worker>,
    /// While it is open, the worker knows that somebody wants what it does.
    requests: Option<io::PipeWriter>,
    lines: mpsc::Receiver<Option<Vec<u8>>>,
}

impl Drop for Asking {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.end();
        }
    }
}

impl Asking {
    fn start(
        program: &std::path::Path,
        command: impl FnOnce(&Worker) -> Result<PrintCommand, Error>,
    ) -> Result<Self, Reason> {
        let start = || -> Result<Self, Error> {
            let (worker, Pipes { requests, replies }) =
                Worker::start_apart(program, "print", PRINT_WORKER_BYTES)?;
            let command = command(&worker)?;
            let mut requests = requests;
            write_message(&mut requests, &Request { id: 1, command })?;
            let (sender, lines) = mpsc::channel();
            listen(replies, move |line| sender.send(line).is_ok())?;
            Ok(Self {
                worker: Some(worker),
                requests: Some(requests),
                lines,
            })
        };
        start().map_err(failed)
    }

    fn process(&self) -> Option<u32> {
        self.worker.as_ref().map(Worker::id)
    }

    fn hear(&self) -> Result<Heard, Reason> {
        let line = match self.lines.recv_timeout(STEP) {
            Err(RecvTimeoutError::Timeout) => return Ok(Heard::Nothing),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return Ok(Heard::End),
            Ok(Some(line)) => line,
        };
        match serde_json::from_slice(&line) {
            Ok(Message::Event(event)) => Ok(Heard::Event(event)),
            Ok(Message::Reply(Reply {
                outcome: Outcome::Ok(answer),
                ..
            })) => Ok(Heard::Answer(answer)),
            _ => {
                trace::event("print_reply_failed");
                Err(Reason::Other)
            }
        }
    }

    /// What it answers, if it does in that time.
    fn answer(
        &mut self,
        patience: Duration,
        is_needless: &dyn Fn() -> bool,
    ) -> Result<PrintAnswer, Reason> {
        let start = Instant::now();
        loop {
            match self.hear()? {
                Heard::Answer(answer) => return Ok(answer),
                Heard::End => return Err(Reason::Crashed),
                Heard::Event(_) | Heard::Nothing => {}
            }
            if is_needless() {
                return Err(Reason::Cancelled);
            }
            if start.elapsed() > patience {
                trace::event("print_silent");
                return Err(Reason::Silent);
            }
        }
    }

    /// Lets the process end by itself, for a while.
    fn wait_for_end(&mut self) {
        self.requests = None;
        let start = Instant::now();
        while start.elapsed() < TO_END && !matches!(self.hear(), Ok(Heard::End)) {}
    }
}

/// The printers that have a job of Leview now, from any of its windows.
static BUSY: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FREE: Condvar = Condvar::new();

/// The turn of a job in its printer. That of Windows that prints to a file loses one of two that begin at the same time, and
/// says nothing. Those of other printers do not wait.
struct Turn(String);

impl Turn {
    /// `tell` hears whether it waits. Nothing if `is_cancelled` says that nobody wants it any more.
    fn wait(printer: &str, tell: &dyn Fn(bool), is_cancelled: &dyn Fn() -> bool) -> Option<Self> {
        let is_busy = |busy: &mut Vec<String>| busy.iter().any(|name| name == printer);
        let mut busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        let has_to_wait = is_busy(&mut busy);
        if has_to_wait {
            tell(true);
        }
        while is_busy(&mut busy) {
            if is_cancelled() {
                return None;
            }
            busy = FREE
                .wait_timeout_while(busy, STEP, is_busy)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        busy.push(printer.to_owned());
        drop(busy);
        if has_to_wait {
            tell(false);
        }
        Some(Self(printer.to_owned()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        busy.retain(|name| *name != self.0);
        FREE.notify_all();
    }
}

/// How a job has ended.
struct End {
    result: Result<(), Reason>,
    /// What its process may have left in the queue, because it ended before it could stop.
    left: Option<Left>,
}

struct Left {
    job: u32,
    /// Another one in the same printer goes after this.
    turn: Turn,
}

impl From<Reason> for End {
    fn from(reason: Reason) -> Self {
        Self {
            result: Err(reason),
            left: None,
        }
    }
}

/// Takes a job out of the queue with a new process. Nobody sees whether it works.
fn forget(program: &std::path::Path, printer: String, title: String, left: Left) {
    let Left { job, turn } = left;
    let command = PrintCommand::Forget {
        printer,
        job,
        title,
    };
    let answer = Asking::start(program, |_| Ok(command))
        .and_then(|mut asking| asking.answer(TO_FORGET, &|| false));
    trace::event(match answer {
        Ok(PrintAnswer::Forgotten(true)) => "print_job_deleted",
        Ok(PrintAnswer::Forgotten(false)) => "print_job_gone",
        _ => "print_job_not_deleted",
    });
    drop(turn);
}

fn send(
    program: &std::path::Path,
    order: &Order,
    output: Option<PathBuf>,
    followed: &Followed,
    news: &Teller,
) -> End {
    let queued = |is_waiting| drop(news.unbounded_send(News::Queued(is_waiting)));
    // Until its process is over.
    let turn = Turn::wait(&order.printer, &queued, &|| followed.is_cancelled());
    let Some(turn) = turn else {
        return Reason::Cancelled.into();
    };
    let asking = Asking::start(program, |worker| {
        let (edit, fonts) = lend_edits(worker, &order.edit)?;
        Ok(PrintCommand::Print {
            printer: order.printer.clone(),
            options: order.options,
            fit: order.fit,
            title: order.title.clone(),
            output: output.as_deref().map(WidePath::from),
            density: order.density,
            pixels: worker.lend_section(&order.picture.section)?,
            size: order.picture.size,
            edit,
            fonts,
            window: order.window.map(|window| window.get() as i64),
        })
    });
    let mut asking = match asking {
        Ok(asking) => asking,
        Err(reason) => return reason.into(),
    };
    let mut job = None;
    let end = follow_job(&mut asking, &mut job, followed, news);
    // Its process ends here at the latest.
    drop(asking);
    match end {
        Ok(result) => End { result, left: None },
        Err(reason) => End {
            result: Err(reason),
            left: job.map(|job| Left { job, turn }),
        },
    }
}

/// Follows a job until Windows has it or the worker says why not. The other error is that of one that has not said anything,
/// or that has to be ended. `job` is its number, once it has one.
fn follow_job(
    asking: &mut Asking,
    job: &mut Option<u32>,
    followed: &Followed,
    news: &Teller,
) -> Result<Result<(), Reason>, Reason> {
    let process = asking.process();
    let mut stopping: Option<Instant> = None;
    loop {
        match asking.hear()? {
            Heard::Event(PrintEvent::Started { job: number }) => {
                *job = Some(number);
                let _ = news.unbounded_send(News::NeedsUser(None));
            }
            Heard::Event(PrintEvent::Progress { percent }) => followed.tell(percent),
            Heard::Event(PrintEvent::WantsFront) => {
                if let Some(process) = process {
                    window::let_in_front(process);
                }
            }
            Heard::Event(PrintEvent::NeedsUser) => {
                let _ = news.unbounded_send(News::NeedsUser(process));
            }
            Heard::Event(PrintEvent::Asking { is_asking }) => {
                // Whoever follows it may be gone.
                let _ = news.unbounded_send(News::Asking(process.filter(|_| is_asking)));
            }
            // Windows has it, so it is printed also if the driver fails now. Until then its process is left alone.
            Heard::Event(PrintEvent::Sent) | Heard::Answer(PrintAnswer::Printed) => {
                asking.wait_for_end();
                return Ok(Ok(()));
            }
            Heard::Answer(answer) => {
                asking.wait_for_end();
                return Ok(refused(answer));
            }
            Heard::End if stopping.is_some() => return Err(Reason::Cancelled),
            Heard::End => {
                trace::event("print_crashed");
                return Err(Reason::Crashed);
            }
            Heard::Nothing => {}
        }
        if stopping.is_none() && followed.is_cancelled() {
            // It knows it by this.
            asking.requests = None;
            stopping = Some(Instant::now());
        }
        if stopping.is_some_and(|since| since.elapsed() > TO_STOP) {
            trace::event("print_ended");
            return Err(Reason::Cancelled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_printer_has_one_job_at_a_time() {
        let (sender, turns) = mpsc::channel();
        let wait = |printer: &str, is_cancelled: bool| {
            let said = Mutex::new(Vec::new());
            let turn = Turn::wait(
                printer,
                &|is_waiting| said.lock().unwrap().push(is_waiting),
                &|| is_cancelled,
            );
            (turn, said.into_inner().unwrap())
        };
        let (first, said) = wait("one", false);
        assert!(first.is_some() && said.is_empty());
        let waiting = thread::spawn(move || {
            let (_turn, said) = wait("one", false);
            sender.send(said).unwrap();
        });
        // Another one does not wait for it, and one that nobody wants does not wait at all.
        assert!(wait("other", true).0.is_some());
        let (cancelled, said) = wait("one", true);
        assert!(cancelled.is_none() && said == [true]);
        assert!(turns.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        let said = turns.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(said, [true, false]);
        waiting.join().unwrap();
    }
}
