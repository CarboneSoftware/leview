//! The logic of Leview that needs neither Windows nor GPUI.

pub mod colour;
pub mod edit;
mod error;
pub mod export_plan;
pub mod facts;
pub mod formats;
pub mod glyphs;
pub mod history;
pub mod ipc;
pub mod limits;
pub mod open_plan;
pub mod picture;
pub mod print;
pub mod queue;
pub mod reopen;
pub mod save;
pub mod sequence;
pub mod settings;
pub mod text;
pub mod text_edit;
pub mod trace;
pub mod update;
pub mod viewport;

pub use error::{Error, ErrorKind};
