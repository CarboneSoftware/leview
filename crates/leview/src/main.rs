//! The executable: what a process of Leview does depends on its arguments.
#![windows_subsystem = "windows"]

mod app;
mod appearance;
mod assets;
mod i18n;
mod licences;
mod media_worker;
mod opening;
mod player;
mod preferences;
mod ui;
mod viewer;
mod windows;
mod workers;

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::{env, io, path};

use gpui::{Application, Platform, QuitMode};
use gpui_platform_windows::WindowsPlatform;
use leview_core::ipc::{OpenRequest, WidePath};
use leview_core::{Error, trace};
use leview_media::Plays;
use leview_win::instance::{self, Instance};
use leview_win::process::{self, WORKER_ARGUMENT};
use leview_win::window::main_screen;

use crate::app::Start;
use crate::appearance::Accents;
use crate::opening::Opening;
use crate::player::Pointer;
use crate::preferences::{Reading, data_folder};
use crate::windows::media::first_stage;

fn main() -> anyhow::Result<()> {
    // Before anything that could load a library.
    process::restrict_libraries()?;
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [first, kind] if first == WORKER_ARGUMENT => work(kind),
        _ => show(args.into_iter().map(PathBuf::from).collect()),
    };
    trace::flush();
    result
}

/// A worker process, which has no window.
fn work(kind: &OsString) -> anyhow::Result<()> {
    let outcome = match kind.to_str() {
        Some("image") => {
            trace::init("image");
            trace::event("process_start");
            leview_image::run().map_err(Error::from)
        }
        Some("media") => {
            trace::init("media");
            trace::event("process_start");
            let cache = data_folder().map(|folder| folder.join("shaders"));
            let cache = cache.as_deref();
            leview_media::run(&media_library()?, &Plays::Video { cache })
        }
        Some("music") => {
            trace::init("music");
            trace::event("process_start");
            leview_media::run(&media_library()?, &Plays::Music)
        }
        _ => anyhow::bail!("there are no workers of that kind"),
    };
    outcome.inspect_err(|error| trace::failure("worker_failed", error))?;
    Ok(())
}

fn media_library() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(leview_media::LIBRARY))
}

/// The process with the windows, or one that hands its files to it.
fn show(paths: Vec<PathBuf>) -> anyhow::Result<()> {
    trace::init("ui");
    trace::event("process_start");

    // The first process may be in another folder.
    let mut paths: Vec<_> = paths
        .into_iter()
        .map(|path| path::absolute(&path).unwrap_or(path))
        .collect();
    let mut first = match claim(&paths) {
        Ok(Instance::HandedOver) => {
            trace::event("handed_over");
            return Ok(());
        }
        Ok(Instance::First(first)) => Some(first),
        // Without this service, Leview works as if it were the only one.
        Err(error) => {
            trace::failure("instance_failed", &error);
            None
        }
    };
    let listener = first.as_mut().and_then(|first| first.listener.take());
    let handed = listener.map(app::listen);

    // Everything that takes time to be ready starts before GPUI, and goes on while it starts.
    let settings = Reading::start();
    let accents = Accents::start();
    let mut files = Vec::new();
    if !paths.is_empty()
        && let Some(screen) = main_screen()
    {
        files.push(Opening::early(paths.remove(0), first_stage(screen)));
    }
    files.extend(paths.into_iter().map(Opening::from));

    let platform = WindowsPlatform::new(false)
        .inspect_err(|error| trace::failure("platform_failed", error))?;
    let platform = Rc::new(platform);
    let pointer = platform.clone();
    let start = Start {
        files,
        handed,
        settings,
        accents,
        pointer: Pointer::new(move || pointer.hide_cursor_until_mouse_moves()),
    };
    Application::with_platform(platform)
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| app::start(start, cx));
    Ok(())
}

fn claim(paths: &[PathBuf]) -> io::Result<Instance> {
    let data_folder = env::var_os("LEVIEW_DATA_DIR").map(PathBuf::from);
    let request = OpenRequest {
        open: paths
            .iter()
            .map(|path| WidePath::from(path.as_path()))
            .collect(),
    };
    instance::claim(&instance::name(data_folder.as_deref())?, &request)
}
