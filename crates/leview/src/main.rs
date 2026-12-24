//! The executable: what a process of Leview does depends on its arguments.
#![windows_subsystem = "windows"]

mod app;
mod assets;
mod i18n;
mod ui;
mod viewer;
mod windows;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Application, QuitMode};
use gpui_platform_windows::WindowsPlatform;
use leview_core::trace;

fn main() -> anyhow::Result<()> {
    trace::init("ui");
    trace::event("process_start");

    let paths = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let platform = WindowsPlatform::new(false).inspect_err(|error| {
        trace::failure("platform_failed", error);
        trace::flush();
    })?;
    Application::with_platform(Rc::new(platform))
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| app::start(paths, cx));
    trace::flush();
    Ok(())
}
