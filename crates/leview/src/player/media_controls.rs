//! What Windows shows of a player outside its window (FR-38): when it is told, and with what.

use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{Global, RenderImage, Window};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use leview_core::picture::PIXEL_BYTES;
use leview_core::trace;
use leview_win::smtc::{Button, Controls, Status};

use crate::ui::frame::native_handle;

/// While it plays, Windows is told again where it is, although it counts by itself.
const AGAIN: Duration = Duration::from_secs(5);
/// A position that is farther than this from the expected one is a jump.
const JUMP_MS: u64 = 1_000;
/// The edge of a picture that is only there for the graphics card.
const EDGE: usize = 1;

/// The controls of a window. The tests use others.
pub trait Shows {
    fn tell(&self, status: Option<Status>);
}

impl Shows for Controls {
    fn tell(&self, status: Option<Status>) {
        Self::tell(self, status);
    }
}

type Start = dyn Fn(&Window) -> Option<(Box<dyn Shows>, UnboundedReceiver<Button>)>;

/// How to get the controls of a window, with what the user asks for in them.
pub struct ControlTools(pub Rc<Start>);

impl Global for ControlTools {}

impl ControlTools {
    pub fn windows() -> Self {
        Self(Rc::new(|window| {
            let handle = native_handle(window)?;
            let (sender, pressed) = unbounded();
            let controls = Controls::new(handle, move |button| {
                // If nobody listens, the window has closed.
                let _ = sender.unbounded_send(button);
            });
            Some((Box::new(controls), pressed))
        }))
    }
}

/// Before the program says otherwise, Windows is told nothing.
impl Default for ControlTools {
    fn default() -> Self {
        Self(Rc::new(|_| None))
    }
}

/// What Windows knows, and since when.
pub struct Told {
    shows: Box<dyn Shows>,
    last: Option<(Status, Instant)>,
}

impl Told {
    pub fn new(shows: Box<dyn Shows>) -> Self {
        Self { shows, last: None }
    }

    pub fn is_shown(&self) -> bool {
        self.last.is_some()
    }

    /// Tells how the player is now, if Windows does not know it or cannot work it out. Nothing if there is no player.
    pub fn follow(&mut self, status: Option<Status>, now: Instant) {
        let is_known = match (&self.last, &status) {
            (None, None) => true,
            (Some((last, at)), Some(status)) => is_expected(last, now - *at, status),
            _ => false,
        };
        if !is_known {
            self.shows.tell(status.clone());
            self.last = status.map(|status| (status, now));
        }
    }
}

/// Whether the player is as it was going to be, that long after `last`.
fn is_expected(last: &Status, after: Duration, status: &Status) -> bool {
    let passed = if last.is_playing {
        (after.as_millis() as f64 * last.speed) as u64
    } else {
        0
    };
    let expected = last.position_ms + passed;
    let is_there = expected.abs_diff(status.position_ms) < JUMP_MS;
    let same = Status {
        position_ms: last.position_ms,
        ..status.clone()
    };
    *last == same && is_there && (after < AGAIN || !last.is_playing)
}

/// The cover on screen as a file for Windows. It is made from its pixels, so nothing of the file of the user is in it.
pub fn png_of(cover: &RenderImage) -> Option<Vec<u8>> {
    let size = cover.size(0);
    let [width, height] = [size.width.0, size.height.0].map(|side| side.max(0) as usize);
    let (inner, rows) = (width.checked_sub(2 * EDGE)?, height.checked_sub(2 * EDGE)?);
    let mut pixels = Vec::with_capacity(inner * rows * PIXEL_BYTES);
    let lines = cover.as_bytes(0)?.chunks_exact(width * PIXEL_BYTES);
    for line in lines.skip(EDGE).take(rows) {
        pixels.extend_from_slice(line.get(EDGE * PIXEL_BYTES..(EDGE + inner) * PIXEL_BYTES)?);
    }
    // They are for the screen: blue goes first.
    for pixel in pixels.as_chunks_mut::<PIXEL_BYTES>().0 {
        pixel.swap(0, 2);
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, inner as u32, rows as u32, ExtendedColorType::Rgba8)
        .inspect_err(|error| trace::failure("cover_failed", error))
        .ok()?;
    Some(png)
}

#[cfg(test)]
pub mod testing {
    use std::cell::RefCell;

    use futures_channel::mpsc::UnboundedSender;
    use gpui::App;

    use super::*;

    /// What Windows was told of a window, how to press its buttons, and whether it still exists.
    pub struct FakeControls {
        pub told: Rc<RefCell<Vec<Option<Status>>>>,
        pub press: UnboundedSender<Button>,
    }

    struct Fake(Rc<RefCell<Vec<Option<Status>>>>);

    impl Shows for Fake {
        fn tell(&self, status: Option<Status>) {
            self.0.borrow_mut().push(status);
        }
    }

    /// Those of each window that has played something, in order.
    pub fn use_fake_controls(cx: &mut App) -> Rc<RefCell<Vec<FakeControls>>> {
        let all = Rc::new(RefCell::new(Vec::new()));
        let made = all.clone();
        cx.set_global(ControlTools(Rc::new(move |_| {
            let told = Rc::default();
            let (press, pressed) = unbounded();
            let fake = Fake(Rc::clone(&told));
            made.borrow_mut().push(FakeControls { told, press });
            Some((Box::new(fake), pressed))
        })));
        all
    }
}

#[cfg(test)]
mod tests {
    use leview_win::smtc::About;

    use super::*;
    use crate::viewer::image::to_image;
    use crate::workers::Pixels;

    #[test]
    fn windows_is_only_told_what_it_cannot_work_out() {
        let at = |position_ms| Status {
            about: About {
                is_video: false,
                title: "Marea baja".to_owned(),
                artist: None,
                album: None,
                cover: None,
            },
            is_playing: true,
            can_go: [true; 2],
            position_ms,
            duration_ms: Some(60_000),
            speed: 2.0,
        };
        let after = Duration::from_millis;
        assert!(is_expected(&at(1_000), after(2_000), &at(5_000)));
        assert!(!is_expected(&at(1_000), after(2_000), &at(3_000)), "a jump");
        assert!(
            !is_expected(&at(1_000), after(5_000), &at(11_000)),
            "it is time"
        );
        let paused = |position_ms| Status {
            is_playing: false,
            ..at(position_ms)
        };
        assert!(is_expected(&paused(1_000), after(60_000), &paused(1_000)));
        assert!(!is_expected(&at(1_000), after(0), &paused(1_000)));
    }

    #[test]
    fn the_cover_for_windows_has_its_colours_and_not_its_edge() {
        // Two pixels, red and blue, with their edges repeated around them.
        let (red, blue) = ([0, 0, 255, 255], [255, 0, 0, 255]);
        let row = [red, red, blue, blue].concat();
        let cover = to_image(Pixels {
            size: [2, 1],
            bytes: row.repeat(3),
        });
        let read = image::load_from_memory(&png_of(&cover).unwrap()).unwrap();
        assert_eq!([read.width(), read.height()], [2, 1]);
        assert_eq!(read.to_rgba8().into_raw(), [255, 0, 0, 255, 0, 0, 255, 255]);
    }
}
