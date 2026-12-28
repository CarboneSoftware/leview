//! Plays video and audio with libmpv, and exports them with FFmpeg.

mod length;
mod mpv;
mod preview;
mod probe;
mod worker;

pub use probe::{PROBE, probe};
pub use worker::{LIBRARY, Plays, run};
