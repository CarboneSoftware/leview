//! The logic of Leview that needs neither Windows nor GPUI.

mod error;
pub mod formats;
pub mod ipc;
pub mod limits;
pub mod open_plan;
pub mod picture;
pub mod queue;
pub mod sequence;
pub mod settings;
pub mod text;
pub mod trace;
pub mod viewport;

pub use error::{Error, ErrorKind};
