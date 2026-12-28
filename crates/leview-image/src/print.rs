//! The print worker: a process that asks something to a printer, or prints one picture, and ends (FR-19). The driver of the
//! printer, which is a program of its maker, works in it. If it fails or never answers, only this process does.
//!
//! It runs as the user and not in the sandbox, because a driver needs the service that prints, the disk and its own windows.
//! So it never sees a file of the user: it gets the pixels already decoded, in memory that it can only read.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::num::NonZeroIsize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use leview_core::edit::EditDoc;
use leview_core::ipc::{
    Block, HandleValue, Outcome, PrintAnswer, PrintCommand, PrintEvent, Reply, Request,
    read_message, write_message,
};
use leview_core::limits::check_image_size;
use leview_core::picture::{self, Size};
use leview_core::print::{Fit, Options};
use leview_core::viewport::Drawing;
use leview_core::{Error, ErrorKind, trace};
use leview_win::drawing::Painter;
use leview_win::link::in_apartment;
use leview_win::print::{self, Band, Job, Need, Owner, cancelled, reason_of};
use leview_win::process;
use leview_win::shm::Lent;
use serde::Serialize;

use crate::compose::{Look, Mosaics, Over, Part, Shown, Source, compose_rows};
use crate::encode::{Pixels, reserve};
use crate::export::receive_edits;

/// How often it is looked at whether the driver has a window open.
const GLANCE: Duration = Duration::from_millis(50);
/// Rows that are drawn at once.
const BAND: u32 = 512;

/// Where the messages go. The standard output is for whatever the driver writes, and leads nowhere.
static MESSAGES: OnceLock<Mutex<File>> = OnceLock::new();

fn say(message: &impl Serialize) -> io::Result<()> {
    let messages = MESSAGES
        .get()
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
    let mut messages = messages.lock().unwrap_or_else(PoisonError::into_inner);
    write_message(&mut *messages, message)
}

/// Does what it is asked for, once. `messages` is the number of the handle where it answers.
pub fn run(messages: HandleValue) -> io::Result<()> {
    process::prepare_worker();
    let messages = process::receive_file(messages)?;
    MESSAGES.get_or_init(|| Mutex::new(messages));
    let mut requests = BufReader::new(io::stdin());
    let Some(Request { id, command }) = read_message(&mut requests)? else {
        return Ok(());
    };
    let is_wanted = Arc::new(AtomicBool::new(true));
    let wanted = is_wanted.clone();
    // Nobody says anything else. When its input ends, nobody waits for it any more.
    thread::Builder::new()
        .name("requests".to_owned())
        .spawn(move || {
            let _ = requests.read(&mut [0]);
            wanted.store(false, Ordering::Relaxed);
        })?;
    // The windows of a driver want their thread like this.
    let answer = in_apartment(move || {
        let work = || answer(command, &is_wanted);
        Ok(catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(io::Error::other("panic"))))
    })?;
    let answer = answer.unwrap_or_else(|error| {
        trace::failure("print_failed", &error);
        PrintAnswer::Refused(reason_of(&error))
    });
    let outcome = Outcome::Ok(answer);
    say(&Reply { id, outcome })
}

fn tell(event: PrintEvent) {
    // If nobody listens, the UI process has ended and this one is about to.
    if let Err(error) = say(&event) {
        trace::failure("event_failed", &error);
    }
}

fn answer(command: PrintCommand, wanted: &Arc<AtomicBool>) -> io::Result<PrintAnswer> {
    match command {
        PrintCommand::Printers => print::list().map(PrintAnswer::Printers),
        PrintCommand::Describe { printer } => print::describe(&printer).map(PrintAnswer::Details),
        PrintCommand::Forget {
            printer,
            job,
            title,
        } => print::forget(&printer, job, &title).map(PrintAnswer::Forgotten),
        PrintCommand::Print {
            printer,
            options,
            fit,
            title,
            output,
            density,
            pixels,
            size,
            edit,
            fonts,
            window,
        } => {
            let picture = Drawable::receive(pixels, size, edit, fonts).map_err(plain)?;
            let window = window.and_then(|window| NonZeroIsize::new(window as isize));
            // Only a printer that asks something needs it, and without the window of Leview there is nobody to answer.
            let owner = window.and_then(|window| Owner::new(window).ok());
            // Whatever happens, it stops looking before the answer.
            let watch = Watch::start(&owner, wanted.clone())?;
            let output = output.map(PathBuf::from);
            let how = (options, fit, density);
            send(
                &picture,
                (&printer, &title, output.as_deref()),
                how,
                (owner, &watch),
                &|| wanted.load(Ordering::Relaxed),
            )?;
            Ok(PrintAnswer::Printed)
        }
    }
}

/// The same error for who prints.
fn plain(error: Error) -> io::Error {
    match error.kind {
        ErrorKind::TooLarge => io::ErrorKind::OutOfMemory.into(),
        _ => io::Error::other(error),
    }
}

/// What is done with a band: its first row, its size and its pixels.
type Each<'a> = dyn FnMut(u32, Size, &[u8]) -> io::Result<()> + 'a;

/// A picture with what the user has done to it.
struct Drawable {
    source: Source<'static>,
    doc: EditDoc,
    over: Over,
}

impl Drawable {
    fn receive(
        pixels: HandleValue,
        size: Size,
        edit: Option<Block>,
        fonts: Vec<Block>,
    ) -> Result<Self, Error> {
        check_image_size(size[0], size[1])?;
        let lent = Lent::receive(pixels, picture::byte_length(size))?;
        let (doc, over) = match edit {
            Some(edit) => receive_edits(edit, fonts)?,
            None => Default::default(),
        };
        let is_transparent = Pixels::new(size, lent.bytes())?.is_transparent();
        Ok(Self {
            // They are read where they are.
            source: Source::new(lent, size, is_transparent)?.with_smaller()?,
            doc,
            over,
        })
    }

    /// Draws a part of it in bands, from the highest one, and gives each one with its first row. It says whether it has
    /// finished, or whether `is_wanted` said no.
    fn bands(
        &self,
        drawing: Drawing,
        is_wanted: &dyn Fn() -> bool,
        each: &mut Each,
    ) -> io::Result<bool> {
        let mut painter = Painter::new()?;
        let part = Part {
            geometry: self.doc.geometry,
            shown: Shown::Result,
            drawing,
            is_rough: false,
        };
        let look = Look {
            geometry: part.geometry,
            shown: part.shown,
            adjust: self.doc.adjust,
        };
        let mut mosaics = Mosaics::default();
        let known = mosaics.follow(&self.source, &look, &self.over, &mut painter, is_wanted);
        if !known.map_err(plain)? {
            return Ok(false);
        }
        let [width, height] = drawing.out;
        let mut bytes = reserve(picture::byte_length([width, BAND.min(height)])).map_err(plain)?;
        for start in (0..height).step_by(BAND as usize) {
            let rows = start..(start + BAND).min(height);
            let size = [width, rows.len() as u32];
            bytes.clear();
            bytes.resize(picture::byte_length(size), 0);
            let done = compose_rows(
                &self.source,
                (&part, self.doc.adjust),
                rows,
                &self.over,
                &mosaics,
                &mut painter,
                &mut bytes,
                is_wanted,
            );
            if !done.map_err(plain)? || !is_wanted() {
                return Ok(false);
            }
            each(start, size, &bytes)?;
        }
        Ok(true)
    }
}

fn send(
    picture: &Drawable,
    (printer, title, output): (&str, &str, Option<&Path>),
    (options, fit, density): (Options, Fit, [f64; 2]),
    (owner, watch): (Option<Owner>, &Watch),
    is_wanted: &dyn Fn() -> bool,
) -> io::Result<()> {
    let size = picture.doc.size(picture.source.size());
    // The driver may ask the user something here.
    let mut job = start((printer, title, output), options, owner, watch, is_wanted)?;
    // Who has it can take it out of the queue if this process ends without a word.
    tell(PrintEvent::Started { job: job.number() });
    // As it is now, and not as it was when the user looked at it.
    let page = *job.page();
    let plan = page
        .lay_out(size, density, fit)
        .plan(size, &page)
        .ok_or_else(|| io::Error::other("nothing of it is on the paper"))?;
    let repeats = u32::from(job.repeats());
    let last = Cell::new(None);
    for sheet in 0..repeats {
        job.start_page()?;
        let is_whole = picture.bands(plan.drawing, is_wanted, &mut |start, size, bytes| {
            // As some drivers do. Only for the tests.
            #[cfg(debug_assertions)]
            if std::env::var_os("LEVIEW_TRIAL_NOISE").is_some() {
                process::babble()?;
            }
            job.draw(&Band {
                bytes,
                size,
                at: [plan.at[0], plan.at[1] + (start * plan.dots) as i32],
                dots: plan.dots,
            })?;
            let end = f64::from(start + size[1]) / f64::from(plan.drawing.out[1]);
            let percent = ((f64::from(sheet) + end) / f64::from(repeats) * 100.0) as u8;
            if last.replace(Some(percent)) != Some(percent) {
                tell(PrintEvent::Progress { percent });
            }
            Ok(())
        })?;
        if !is_whole {
            // What has begun goes away without being printed.
            return Err(cancelled());
        }
        job.end_page()?;
    }
    if !is_wanted() {
        return Err(cancelled());
    }
    job.finish()?;
    // Before the driver lets go of what it has, which may also fail.
    tell(PrintEvent::Sent);
    Ok(())
}

/// Begins the job. What Windows and the driver ask belongs to `owner`, and never to a window of others.
fn start(
    (printer, title, output): (&str, &str, Option<&Path>),
    options: Options,
    owner: Option<Owner>,
    watch: &Watch,
    is_wanted: &dyn Fn() -> bool,
) -> io::Result<Job> {
    /// A driver that insists after these is not used.
    const TRIES: usize = 3;
    let mut needs_front = false;
    for _ in 0..TRIES {
        let goes_on = |asks: bool| {
            if !asks && !needs_front {
                // Whoever prints without a question does not lose the window where he is.
                return is_wanted();
            }
            let owner = owner.as_ref();
            owner.is_some_and(|owner| {
                let tell = |need| {
                    tell(match need {
                        Need::Permission => PrintEvent::WantsFront,
                        Need::User => PrintEvent::NeedsUser,
                    });
                };
                owner.come_forward(&tell, is_wanted)
            })
        };
        let job = Job::start(printer, options, title, output, &goes_on);
        // Its window took the one of somebody else, because the user went there at that moment. It was closed.
        needs_front = watch.has_closed();
        if job.is_ok() || !needs_front || !is_wanted() {
            return job;
        }
    }
    Err(io::Error::other("its windows are always of others"))
}

/// Looks for windows of the driver while something is printed. It tells that there is one, and closes it if it belongs to a
/// window of others or if nobody wants the job any more: only so is the other window enabled again.
struct Watch {
    is_over: Arc<AtomicBool>,
    has_closed: Arc<AtomicBool>,
}

impl Watch {
    fn start(owner: &Option<Owner>, wanted: Arc<AtomicBool>) -> io::Result<Self> {
        let this = Self {
            is_over: Arc::default(),
            has_closed: Arc::default(),
        };
        let (is_over, has_closed) = (this.is_over.clone(), this.has_closed.clone());
        let owner = owner.as_ref().and_then(Owner::number);
        thread::Builder::new()
            .name("windows of the printer".to_owned())
            .spawn(move || {
                let mut before = None;
                while !is_over.load(Ordering::Relaxed) {
                    let mut windows = print::asking(owner);
                    if !wanted.load(Ordering::Relaxed) {
                        windows.iter().copied().for_each(print::close);
                    }
                    windows.retain(|window| {
                        let is_of_others = print::is_of_others(*window);
                        if is_of_others {
                            has_closed.store(true, Ordering::Relaxed);
                            print::close(*window);
                        }
                        !is_of_others
                    });
                    let front = windows.first().copied();
                    if front.is_some() != before.is_some() {
                        tell(PrintEvent::Asking {
                            is_asking: front.is_some(),
                        });
                    }
                    before = front;
                    thread::sleep(GLANCE);
                }
            })?;
        Ok(this)
    }

    /// Whether it has closed a window that was of others since the last time.
    fn has_closed(&self) -> bool {
        self.has_closed.swap(false, Ordering::Relaxed)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}
