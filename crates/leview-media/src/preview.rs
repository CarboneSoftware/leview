//! The small pictures over the timeline (FR-24): a second player, which draws in memory and never plays. It starts when
//! the first picture is asked for, and ends when nobody has looked at one for a while, so a window that does not use it
//! has nothing of it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use leview_core::picture::{self, PIXEL_BYTES, Size};
use leview_core::{Error, ErrorKind, trace};
use leview_win::shm::Canvas;

use crate::mpv::{Drawing, Event, Mpv};
use crate::worker::{lavf_options, safe_options, seconds};

/// What is different from the player of the window. The last value of an option is the one that counts.
const OPTIONS: [(&str, &str); 22] = [
    ("vo", "libmpv"),
    // It must not take the graphics card from what plays.
    ("hwdec", "no"),
    // One frame at a time, so that the first one does not wait for the next ones.
    ("vd-lavc-threads", "2"),
    ("vd-lavc-o", "thread_type=slice"),
    // What this loses is not seen in a small picture.
    ("vd-lavc-skiploopfilter", "all"),
    ("vd-lavc-fast", "yes"),
    ("sws-fast", "yes"),
    ("pause", "yes"),
    ("hr-seek", "no"),
    ("aid", "no"),
    ("sid", "no"),
    ("sub-auto", "no"),
    ("ao", "null"),
    ("video-timing-offset", "0"),
    ("stop-screensaver", "no"),
    // Only what is needed for a picture is read.
    ("cache", "no"),
    ("demuxer-readahead-secs", "0"),
    ("demuxer-max-bytes", "1MiB"),
    ("demuxer-max-back-bytes", "0"),
    // The size already has the proportions, and the picture is turned here.
    ("keepaspect", "no"),
    ("video-rotate", "no"),
    ("deinterlace", "no"),
];

/// How long the second player waits for another picture before it ends. Starting again takes about a tenth of a
/// second, and until it ends the processes of the window have some 70 MB more with a long film.
const IDLE: Duration = Duration::from_secs(3);
/// How long a picture can take, also on a slow drive.
const LIMIT: Duration = Duration::from_secs(5);
/// The least time between the end of a picture and the start of the next one, so that a pointer that moves without rest
/// leaves the processor to what plays.
const REST: Duration = Duration::from_millis(30);
/// How much before the point it is looked for in an MPEG stream, where the search finds the key picture after it.
const EARLIER_MS: u64 = 3_000;

/// Numbers of the commands of this player.
const OPEN: u64 = 1;
const SEEK: u64 = 2;
const STOP: u64 = 3;
const QUIET: u64 = 0;

/// The number of a request, and the size of its picture.
pub type Answer = (u64, Result<Size, Error>);

/// A video, as the player of the window knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Film {
    /// As mpv takes it.
    pub path: String,
    /// It has no index.
    pub is_mpeg: bool,
    /// Degrees that it is turned clockwise to be upright.
    pub rotation: u32,
}

/// A picture that is asked for.
pub struct Wanted {
    pub id: u64,
    pub film: Film,
    pub ms: u64,
    /// The most that it can take.
    pub size: Size,
    pub canvas: Canvas,
}

enum Ask {
    Show(Box<Wanted>),
    /// Nobody looks any more. The next one may be of the same file.
    End,
    /// The file is needed no more.
    Close,
}

/// Who asks for the pictures. All of it is done in another thread, so what plays never waits for it.
pub struct Previews {
    library: PathBuf,
    /// The player to wake up when there is an answer.
    player: Arc<Mpv>,
    answers: Sender<Answer>,
    thread: Option<(Sender<Ask>, thread::Thread)>,
}

impl Previews {
    pub fn new(library: &Path, player: Arc<Mpv>, answers: Sender<Answer>) -> Self {
        Self {
            library: library.to_owned(),
            player,
            answers,
            thread: None,
        }
    }

    /// Asks for a picture, instead of any other one that is not drawn yet.
    pub fn show(&mut self, wanted: Wanted) -> Result<(), Error> {
        self.start()?;
        self.ask(Ask::Show(Box::new(wanted)));
        Ok(())
    }

    /// Nobody looks at the pictures. What was being done is left.
    pub fn end(&self) {
        self.ask(Ask::End);
    }

    /// Lets go of the file.
    pub fn close(&self) {
        self.ask(Ask::Close);
    }

    fn ask(&self, ask: Ask) {
        if let Some((asks, thread)) = &self.thread
            && asks.send(ask).is_ok()
        {
            thread.unpark();
        }
    }

    fn start(&mut self) -> Result<(), Error> {
        if self.thread.is_some() {
            return Ok(());
        }
        let (sender, asks) = mpsc::channel();
        let (library, player) = (self.library.clone(), self.player.clone());
        let answers = self.answers.clone();
        let handle = thread::Builder::new()
            .name("preview".to_owned())
            .spawn(move || {
                let answer = |id, result| {
                    if answers.send((id, result)).is_ok() {
                        player.wake();
                    }
                };
                serve(&library, &asks, &answer);
            })?;
        self.thread = Some((sender, handle.thread().clone()));
        Ok(())
    }
}

/// A player lives from a request until nobody has asked for anything in a while.
fn serve(library: &Path, asks: &Receiver<Ask>, answer: &dyn Fn(u64, Result<Size, Error>)) {
    while let Ok(ask) = asks.recv() {
        let Ask::Show(wanted) = ask else {
            continue;
        };
        let id = wanted.id;
        let ended = (|| {
            let mpv = start_mpv(library)?;
            let drawing = Drawing::new(&mpv, thread::current())?;
            trace::event("preview_started");
            Session::new(&mpv, drawing, answer).run(*wanted, asks);
            Ok(())
        })();
        if let Err(error) = ended {
            trace::failure("preview_failed", &error);
            answer(id, Err(error));
        }
        trace::event("preview_ended");
    }
}

fn start_mpv(library: &Path) -> Result<Mpv, Error> {
    let lavf = lavf_options();
    let mut options = safe_options(&lavf);
    options.extend(OPTIONS);
    let mut mpv = Mpv::new(library, &options)?;
    mpv.tell(thread::current());
    Ok(mpv)
}

/// The picture that is being looked for.
struct Current {
    wanted: Wanted,
    until: Instant,
    /// The size with which it is drawn already.
    drawn: Option<Size>,
}

struct Session<'a> {
    mpv: &'a Mpv,
    drawing: Drawing<'a>,
    answer: &'a dyn Fn(u64, Result<Size, Error>),
    /// The file that is open, or being opened.
    film: Option<Film>,
    /// It is being closed. Until it is, what the player says is about what was asked before.
    is_closing: bool,
    /// The picture as it is in the file, with square pixels.
    whole: Option<Size>,
    current: Option<Current>,
    next: Option<Wanted>,
    /// The last time that somebody looked.
    used: Instant,
    /// Until when nothing else is begun.
    rest: Option<Instant>,
}

impl<'a> Session<'a> {
    fn new(
        mpv: &'a Mpv,
        drawing: Drawing<'a>,
        answer: &'a dyn Fn(u64, Result<Size, Error>),
    ) -> Self {
        Self {
            mpv,
            drawing,
            answer,
            film: None,
            is_closing: false,
            whole: None,
            current: None,
            next: None,
            used: Instant::now(),
            rest: None,
        }
    }

    /// Works until nobody has asked for anything in a while, or the window has closed.
    fn run(mut self, first: Wanted, asks: &Receiver<Ask>) {
        self.next = Some(first);
        loop {
            loop {
                match asks.try_recv() {
                    Ok(ask) => self.hear(ask),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            // First of all, because the player waits for it.
            if self.drawing.is_needed() {
                self.draw();
            }
            loop {
                match self.mpv.wait(0.0) {
                    Event::Nothing => break,
                    Event::Shutdown => return self.give_up("the player has ended"),
                    event => self.react(event),
                }
            }
            let now = Instant::now();
            if self
                .current
                .as_ref()
                .is_some_and(|current| now >= current.until)
            {
                self.fail(Error::new(ErrorKind::Damaged, "the picture takes too long"));
                self.stop();
            }
            if self.rest.is_some_and(|rest| now >= rest) {
                self.rest = None;
            }
            if self.current.is_none()
                && self.rest.is_none()
                && !self.is_closing
                && let Some(wanted) = self.next.take()
            {
                self.begin(wanted);
            }
            let idle = self.used + IDLE;
            if self.current.is_none() && now >= idle {
                return self.give_up("the player does not close the file");
            }
            let until = match (&self.current, self.rest) {
                (Some(current), _) => current.until,
                (None, Some(rest)) if self.next.is_some() => rest,
                (None, _) => idle,
            };
            let left = until.saturating_duration_since(Instant::now());
            // Whatever happens next wakes it up, also if it has already happened.
            thread::park_timeout(left);
        }
    }

    fn hear(&mut self, ask: Ask) {
        self.used = Instant::now();
        match ask {
            Ask::Show(wanted) => {
                if let Some(old) = self.next.replace(*wanted) {
                    self.refuse(old.id);
                }
            }
            Ask::End | Ask::Close => {
                if let Some(old) = self.next.take() {
                    self.refuse(old.id);
                }
                let is_working = self.current.is_some();
                if let Some(current) = self.current.take() {
                    self.refuse(current.wanted.id);
                }
                // The player cannot leave a search halfway without closing the file.
                if is_working || matches!(ask, Ask::Close) {
                    self.stop();
                }
            }
        }
    }

    fn refuse(&self, id: u64) {
        (self.answer)(id, Err(internal("nobody looks at it any more")));
    }

    fn give_up(&mut self, why: &str) {
        let current = self.current.take().map(|current| current.wanted.id);
        let next = self.next.take().map(|wanted| wanted.id);
        for id in current.into_iter().chain(next) {
            (self.answer)(id, Err(internal(why)));
        }
    }

    fn fail(&mut self, error: Error) {
        if let Some(current) = self.current.take() {
            // It may have taken longer than `IDLE`, and somebody can be waiting for the next one.
            self.used = Instant::now();
            trace::failure("preview_failed", &error);
            (self.answer)(current.wanted.id, Err(error));
        }
    }

    fn stop(&mut self) {
        if self.film.take().is_some() {
            self.is_closing = self.mpv.command(STOP, &["stop"]).is_ok();
        }
    }

    fn begin(&mut self, wanted: Wanted) {
        let result = self.look_for(&wanted);
        self.current = Some(Current {
            wanted,
            until: Instant::now() + LIMIT,
            drawn: None,
        });
        if let Err(error) = result {
            self.film = None;
            self.fail(error);
        }
    }

    fn look_for(&mut self, wanted: &Wanted) -> Result<(), Error> {
        let Wanted { film, ms, .. } = wanted;
        let ms = if film.is_mpeg {
            ms.saturating_sub(EARLIER_MS)
        } else {
            *ms
        };
        // A search for the beginning of a stream would miss its first pictures.
        let is_start = film.is_mpeg && ms == 0;
        if self.film.as_ref() == Some(film) && !is_start {
            return self
                .mpv
                .command(SEEK, &["seek", &seconds(ms), "absolute+keyframes"]);
        }
        self.whole = None;
        self.film = Some(film.clone());
        let start = if ms == 0 {
            "none".to_owned()
        } else {
            seconds(ms)
        };
        self.mpv.command(QUIET, &["set", "start", &start])?;
        self.mpv.command(OPEN, &["loadfile", &film.path])
    }

    fn react(&mut self, event: Event) {
        match event {
            Event::Answer(STOP, _) => self.is_closing = false,
            _ if self.is_closing => {}
            Event::Answer(OPEN | SEEK, Some(error)) => self.fail(error),
            Event::Redirected => {
                self.fail(internal("it is a list of files"));
                self.stop();
            }
            // Without an error, it is one that was closed from here.
            Event::Ended(Some(error)) => {
                self.film = None;
                self.fail(error);
            }
            Event::Restarted => self.finish(),
            _ => {}
        }
    }

    /// Draws the picture that the player shows now. Nobody may be waiting for it.
    fn draw(&mut self) {
        // The size is not known until the first one of a file is drawn, which only lets the player go on.
        let size = self.size().unwrap_or([1, 1]);
        match self.drawing.draw(size) {
            Ok(()) => {
                if let Some(current) = &mut self.current {
                    current.drawn = Some(size);
                }
            }
            Err(error) => self.fail(error),
        }
    }

    /// The size of the picture before it is turned.
    fn size(&self) -> Option<Size> {
        let Wanted { size, film, .. } = &self.current.as_ref()?.wanted;
        let lies = film.rotation % 180 == 90;
        let turn = |[width, height]: Size| {
            if lies {
                [height, width]
            } else {
                [width, height]
            }
        };
        Some(turn(picture::filling(turn(self.whole?), *size)))
    }

    /// The player has reached the point, and its picture is drawn.
    fn finish(&mut self) {
        let Some(Current { drawn, .. }) = &self.current else {
            return;
        };
        let Some(drawn) = *drawn else {
            return self.fail(Error::new(ErrorKind::Damaged, "there is no picture"));
        };
        let side = |name| u32::try_from(self.mpv.integer(name)?).ok();
        let whole = side("video-params/dw").zip(side("video-params/dh"));
        self.whole = whole.map(|(width, height)| [width, height]);
        let Some(size) = self.size() else {
            return self.fail(Error::new(ErrorKind::Damaged, "the picture has no size"));
        };
        if size != drawn
            && let Err(error) = self.drawing.draw(size)
        {
            return self.fail(error);
        }
        let Some(Current { mut wanted, .. }) = self.current.take() else {
            return;
        };
        self.used = Instant::now();
        self.rest = Some(self.used + REST);
        let turns = wanted.film.rotation / 90;
        let turned = write(&self.drawing, size, turns, wanted.canvas.bytes());
        (self.answer)(wanted.id, Ok(turned));
    }
}

/// Writes the picture upright and without space between rows, after so many turns of 90° clockwise. It says its size.
fn write(drawing: &Drawing<'_>, size: Size, turns: u32, canvas: &mut [u8]) -> Size {
    let [width, height] = size.map(|side| side as usize);
    let turned = if turns % 2 == 1 {
        [size[1], size[0]]
    } else {
        size
    };
    let across = turned[0] as usize;
    let canvas = canvas.as_chunks_mut::<PIXEL_BYTES>().0;
    for y in 0..height {
        let row = drawing.row(size, y).as_chunks::<PIXEL_BYTES>().0;
        for (x, [blue, green, red, _]) in row.iter().enumerate() {
            let [left, top] = place([x, y], [width, height], turns);
            canvas[top * across + left] = [*blue, *green, *red, u8::MAX];
        }
    }
    turned
}

/// Where a point of a picture is after so many turns of 90° clockwise.
fn place([x, y]: [usize; 2], [width, height]: [usize; 2], turns: u32) -> [usize; 2] {
    match turns % 4 {
        0 => [x, y],
        1 => [height - 1 - y, x],
        2 => [width - 1 - x, height - 1 - y],
        _ => [y, width - 1 - x],
    }
}

fn internal(detail: &str) -> Error {
    Error::new(ErrorKind::Internal, detail)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::os::windows::io::{AsHandle, IntoRawHandle};

    use leview_win::shm::Section;

    use super::*;

    fn whole(path: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        std::path::absolute(root.join(path)).unwrap()
    }

    /// Needs libmpv and the files of `cargo xtask fixtures`.
    #[test]
    fn a_picture_that_takes_too_long_does_not_take_the_next_one_with_it() {
        const SIZE: Size = [32, 18];
        let film = whole("target/fixtures/video/long-90min.mkv");
        let section = Section::new(picture::byte_length(SIZE)).unwrap();
        let wanted = |id| {
            let handle = section.as_handle().try_clone_to_owned().unwrap();
            let handle = handle.into_raw_handle() as u64;
            Wanted {
                id,
                film: Film {
                    path: film.to_str().unwrap().to_owned(),
                    is_mpeg: false,
                    rotation: 0,
                },
                ms: 60_000,
                size: SIZE,
                canvas: Canvas::receive(handle, picture::byte_length(SIZE)).unwrap(),
            }
        };
        let mpv = start_mpv(&whole("native/cache/mpv/libmpv-2.dll")).unwrap();
        let drawing = Drawing::new(&mpv, thread::current()).unwrap();
        let answers = RefCell::new(Vec::new());
        let answer = |id, size: Result<Size, Error>| answers.borrow_mut().push((id, size.is_ok()));
        let mut session = Session::new(&mpv, drawing, &answer);
        // The first one was begun so long ago that its time is over, and its file has to be closed.
        session.begin(wanted(1));
        let now = Instant::now();
        session.used = now.checked_sub(LIMIT).unwrap();
        session.current.as_mut().unwrap().until = now;
        let (_asks, received) = mpsc::channel();
        session.run(wanted(2), &received);
        assert_eq!(answers.into_inner(), [(1, false), (2, true)]);
    }
}
