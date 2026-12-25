//! Plays video and audio with libmpv, and exports them with FFmpeg.

mod length;
mod mpv;
mod worker;

pub use worker::{LIBRARY, Plays, run};
