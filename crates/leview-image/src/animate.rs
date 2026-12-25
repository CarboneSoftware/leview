//! Plays an animation: a thread decodes its frames one by one and leaves them in a ring of shared memory. It
//! never goes further than the ring, so that a long animation takes no more memory or time than what is
//! seen of it (FR-09).

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use leview_core::formats::FormatId;
use leview_core::ipc::{FRAME_SLOTS, ImageEvent};
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind, trace};
use leview_win::shm::Canvas;

use crate::decode::frames;
use crate::failure;

/// Many files ask for no time at all, or for less than old programs could give. All browsers show those frames
/// for this long, and their authors count on it.
const HASTY_MS: u32 = 10;
const USUAL_MS: u32 = 100;

/// An animation that is playing. It ends with this value.
pub struct Animation {
    free: Sender<usize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Animation {
    /// `bytes` are those of the file, and each canvas has room for a frame drawn with the size `out`.
    pub fn start(
        bytes: Arc<Vec<u8>>,
        format: FormatId,
        out: Size,
        canvases: [Canvas; FRAME_SLOTS],
        tell: impl Fn(ImageEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let (free, slots) = mpsc::channel();
        for slot in 0..FRAME_SLOTS {
            // The other end is in this function.
            let _ = free.send(slot);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut ring = Ring {
            canvases,
            slots,
            stop: Arc::clone(&stop),
        };
        let thread = thread::Builder::new()
            .name("animation".to_owned())
            .spawn(move || {
                // Some broken files make a decoder panic.
                let played = catch_unwind(AssertUnwindSafe(|| {
                    play(&bytes, format, out, &mut ring, &tell)
                }))
                .unwrap_or_else(|_| Err(failure(ErrorKind::Damaged, "panic in a frame")));
                if let Err(error) = played {
                    trace::failure("animation_failed", &error);
                }
                if !ring.is_stopped() {
                    tell(ImageEvent::AnimationEnd);
                }
            })?;
        Ok(Self {
            free,
            stop,
            thread: Some(thread),
        })
    }

    /// The UI process does not need the frame of that slot any more.
    pub fn release(&self, slot: usize) {
        // If it has ended, nobody waits for it.
        let _ = self.free.send(slot);
    }
}

impl Drop for Animation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // It may be waiting for a slot.
        let _ = self.free.send(0);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Ring {
    canvases: [Canvas; FRAME_SLOTS],
    slots: Receiver<usize>,
    stop: Arc<AtomicBool>,
}

impl Ring {
    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Waits for a slot. Nothing if the animation has to stop.
    fn next(&mut self) -> Option<(usize, &mut Canvas)> {
        let slot = self.slots.recv().ok()?;
        if self.is_stopped() {
            return None;
        }
        Some((slot, self.canvases.get_mut(slot)?))
    }
}

/// Plays as many times as the file says. One that is cut plays the frames that it has.
fn play(
    bytes: &[u8],
    format: FormatId,
    out: Size,
    ring: &mut Ring,
    tell: &impl Fn(ImageEvent),
) -> Result<(), Error> {
    let mut played = 0;
    loop {
        let mut frames = frames(bytes, format)?;
        let mut count = 0;
        for frame in &mut frames {
            let (picture, delay_ms) = match frame {
                Ok(frame) => frame,
                Err(error) if count == 0 => return Err(error),
                Err(_) => break,
            };
            let Some((slot, canvas)) = ring.next() else {
                return Ok(());
            };
            let [width, height] = picture.size();
            let canvas = canvas.bytes();
            if canvas.len() != picture::byte_length(out) {
                return Err(failure(
                    ErrorKind::Internal,
                    "the section is of another size",
                ));
            }
            picture.render([0, 0, width, height], out, canvas)?;
            tell(ImageEvent::Frame {
                slot,
                delay_ms: if delay_ms <= HASTY_MS {
                    USUAL_MS
                } else {
                    delay_ms
                },
                index: count,
            });
            count += 1;
        }
        played += 1;
        // A single frame does not move, however many times it plays.
        if count < 2 || frames.times.is_some_and(|times| played >= times) {
            return Ok(());
        }
    }
}
