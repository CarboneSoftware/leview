//! The logic of Leview that needs neither Windows nor GPUI.

mod error;
pub mod formats;
pub mod ipc;
pub mod limits;
pub mod picture;
pub mod settings;
pub mod trace;

pub use error::{Error, ErrorKind};
