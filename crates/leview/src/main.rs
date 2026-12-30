//! The executable: what a process of Leview does depends on its arguments.
#![windows_subsystem = "windows"]

mod activation;
mod app;
mod appearance;
mod assets;
mod background;
mod default_app;
mod editor;
mod file_actions;
mod history;
mod i18n;
mod info;
mod licences;
mod media_worker;
mod numbers;
mod opening;
mod player;
mod preferences;
mod print;
mod printing;
mod saving;
mod ui;
mod update;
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
use leview_core::reopen::{self, Reopened};
use leview_core::{Error, trace};
use leview_media::Plays;
use leview_win::activation::EMBEDDING_ARGUMENT;
use leview_win::instance::{self, First, Instance};
use leview_win::process::{self, WORKER_ARGUMENT};
use leview_win::sandbox::Sandbox;
use leview_win::startup::{self, BACKGROUND_ARGUMENT};
use leview_win::window::main_screen;
use leview_win::{identity, locale, registration};

use crate::activation::Activation;
use crate::app::{Origin, Start};
use crate::appearance::Accents;
use crate::i18n::{Language, Texts};
use crate::opening::Opening;
use crate::player::Pointer;
use crate::preferences::{IS_TRIAL, Reading, data_folder, own_folder, sandbox};
use crate::windows::media::first_stage;

/// What the installer asks for before and after it copies the program.
const REGISTER_ARGUMENT: &str = "--register";
const UNREGISTER_ARGUMENT: &str = "--unregister";
/// What it starts Leview with after an update, to open again the windows that there were.
const AFTER_UPDATE_ARGUMENT: &str = "--after-update";

fn main() -> anyhow::Result<()> {
    // Before anything that could load a library.
    process::restrict_libraries()?;
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [first, kind, trace @ ..] if first == WORKER_ARGUMENT => work(kind, trace.first()),
        [only] if IS_TRIAL && is_for_windows(only) => {
            Err(anyhow::anyhow!("Windows knows nothing of a trial"))
        }
        [only] if only == REGISTER_ARGUMENT => register(),
        [only] if only == UNREGISTER_ARGUMENT => unregister(),
        [only] if only.eq_ignore_ascii_case(EMBEDDING_ARGUMENT) => embedded(),
        [only] if only == AFTER_UPDATE_ARGUMENT => show_again(),
        [only] if only == BACKGROUND_ARGUMENT => stay_hidden(None),
        _ => show(args.into_iter().map(PathBuf::from).collect(), None, None),
    };
    trace::flush();
    result
}

/// Whether an argument is of those that change or use what Windows knows of the Leview of the user.
fn is_for_windows(argument: &OsString) -> bool {
    argument == REGISTER_ARGUMENT
        || argument == UNREGISTER_ARGUMENT
        || argument.eq_ignore_ascii_case(EMBEDDING_ARGUMENT)
}

/// A worker process, which has no window. Those in the sandbox get the file of their events already open, by the number
/// `trace`, because there they open nothing.
fn work(kind: &OsString, trace: Option<&OsString>) -> anyhow::Result<()> {
    let outcome = match kind.to_str() {
        Some("image") => {
            confined("image", trace);
            leview_image::run().map_err(Error::from)
        }
        Some("export") => {
            confined("export", trace);
            leview_image::run_export().map_err(Error::from)
        }
        // It runs as the user: the program of the maker of the printer works in it.
        Some("print") => {
            trace::init("print");
            trace::event("process_start");
            // For it, the number is that of the handle for its messages.
            let messages = trace.and_then(|number| number.to_str()?.parse().ok());
            let messages = messages.ok_or_else(|| anyhow::anyhow!("it has nowhere to answer"))?;
            leview_image::run_print(messages).map_err(Error::from)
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

fn confined(process: &'static str, trace: Option<&OsString>) {
    let trace = trace.and_then(|number| number.to_str()?.parse().ok());
    if let Some(file) = trace.and_then(|number| process::receive_file(number).ok()) {
        trace::init_in(process, file);
    }
    trace::event("process_start");
}

fn media_library() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(leview_media::LIBRARY))
}

/// Tells Windows what Leview opens and to start it with the user, and lets the workers of the images run this program. That permission goes away with the
/// file that an update replaces, and without it the first image would take longer.
fn register() -> anyhow::Result<()> {
    if let Err(error) = sandbox().prepare(&env::current_exe()?) {
        trace::failure("sandbox_failed", &error);
    }
    let texts = Texts::new(Language::for_windows(&locale::display_languages()));
    let description = texts.text("application-description");
    registration::register(&env::current_exe()?, &description)?;
    // From the first installation, unless the user has turned it off since. Leview works the same without it.
    if own_folder().is_none()
        && background::is_wanted()
        && let Err(error) = startup::set(true)
    {
        trace::failure("startup_failed", &error);
    }
    Ok(())
}

/// Undoes what the installer and the first image left in Windows. A failure of one does not stop the other.
fn unregister() -> anyhow::Result<()> {
    let sandbox = Sandbox::new(true).remove();
    // One with a data folder of its own has never been there.
    let startup = own_folder().map_or_else(startup::remove, |_| Ok(()));
    registration::unregister()?;
    startup?;
    Ok(sandbox?)
}

/// What the process with the windows does first, whoever starts it.
fn begin_interface() {
    trace::init("ui");
    trace::event("process_start");
    let id = if IS_TRIAL {
        identity::TRIAL_ID
    } else {
        identity::ID
    };
    match identity::assume(id) {
        Ok(()) => trace::event("identified"),
        // Windows works out a name by itself, and Leview works the same.
        Err(error) => trace::failure("identity_failed", &error),
    }
}

/// COM starts the program because the user opens files in File Explorer, and gives them once it is ready.
fn embedded() -> anyhow::Result<()> {
    begin_interface();
    let mut activation = Activation::start()?;
    match activation.first() {
        Some(paths) => show(paths, Some(activation), None),
        None => {
            trace::event("nothing_to_open");
            Ok(())
        }
    }
}

/// The installer has ended. The windows of before come back, also if it did not do its work.
fn show_again() -> anyhow::Result<()> {
    let list = data_folder().map(|folder| folder.join(reopen::FILE));
    let reopened = list.map(|list| reopen::take(&list)).transpose();
    let reopened = reopened.unwrap_or_else(|error| {
        trace::failure("reopen_failed", &error);
        None
    });
    let reopened = reopened.unwrap_or_default();
    // The user had closed them all while the new version was on its way.
    if reopened.is_empty() && background::is_wanted() {
        return stay_hidden(Some(reopened));
    }
    // For another process of Leview, if the user has already opened one.
    let files = reopened.iter().flat_map(|window| window.files.clone());
    show(files.collect(), None, Some(reopened))
}

/// Windows starts Leview with the user, or an update has ended without windows to open again. Nothing is shown, whatever
/// happens: if another process of Leview is running, or the user does not want this one, it just ends.
fn stay_hidden(reopened: Option<Vec<Reopened>>) -> anyhow::Result<()> {
    begin_interface();
    if !background::is_wanted() {
        trace::event("background_off");
        return Ok(());
    }
    match instance::claim_quietly(&instance::name(own_folder().as_deref())?) {
        Ok(Some(first)) => {
            let shown = Shown {
                paths: Vec::new(),
                origin: Origin::Start,
                reopened,
                is_hidden: true,
            };
            run(Some(first), None, shown)
        }
        Ok(None) => {
            trace::event("already_running");
            Ok(())
        }
        // Nobody could open a file in it.
        Err(error) => {
            trace::failure("instance_failed", &error);
            Ok(())
        }
    }
}

/// The process with the windows, or one that hands its files to it. `activation` brings the files that come from
/// File Explorer, if it is what started this process. After an update, `reopened` has the windows that there were.
fn show(
    paths: Vec<PathBuf>,
    mut activation: Option<Activation>,
    reopened: Option<Vec<Reopened>>,
) -> anyhow::Result<()> {
    let origin = if activation.is_some() {
        Origin::Outside
    } else {
        begin_interface();
        Origin::Start
    };

    // The first process may be in another folder.
    let mut paths: Vec<_> = paths
        .into_iter()
        .map(|path| path::absolute(&path).unwrap_or(path))
        .collect();
    let first = loop {
        match claim(&paths) {
            Ok(Instance::HandedOver) => trace::event("handed_over"),
            Ok(Instance::First(first)) => break Some(first),
            // Without this service, Leview works as if it were the only one.
            Err(error) => {
                trace::failure("instance_failed", &error);
                break None;
            }
        }
        // File Explorer may have brought more files here meanwhile.
        match activation.as_mut().and_then(Activation::next) {
            Some(more) => paths = more,
            None => return Ok(()),
        }
    };
    let shown = Shown {
        paths,
        origin,
        reopened,
        is_hidden: false,
    };
    run(first, activation, shown)
}

/// What the program shows first.
struct Shown {
    paths: Vec<PathBuf>,
    origin: Origin,
    reopened: Option<Vec<Reopened>>,
    is_hidden: bool,
}

/// The process with the windows, from here to its end. It is not `first` if it could not be known whether there is another.
fn run(
    mut first: Option<First>,
    mut activation: Option<Activation>,
    shown: Shown,
) -> anyhow::Result<()> {
    let Shown {
        mut paths,
        origin,
        reopened,
        is_hidden,
    } = shown;
    // One with a data folder of its own, such as those of the tests, leaves the files of the user alone.
    if activation.is_none() && own_folder().is_none() {
        activation = Activation::start()
            .inspect_err(|error| trace::failure("activation_failed", error))
            .ok();
    }
    let listener = first.as_mut().and_then(|first| first.listener.take());
    let handed = listener.map(app::listen);

    // Everything that takes time to be ready starts before GPUI, and goes on while it starts.
    let settings = Reading::start();
    let accents = Accents::start();
    let mut files = Vec::new();
    // Those of the windows that come back are opened with them.
    if reopened.is_some() {
        paths.clear();
    }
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
        origin,
        activation,
        handed,
        settings,
        accents,
        pointer: Pointer::new(move || pointer.hide_cursor_until_mouse_moves()),
        reopened,
        is_hidden,
    };
    Application::with_platform(platform)
        .with_assets(assets::Assets)
        // It ends when there are no windows and nothing on its way: `app::end_without_windows`.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| app::start(start, cx));
    Ok(())
}

fn claim(paths: &[PathBuf]) -> io::Result<Instance> {
    let request = OpenRequest {
        open: paths
            .iter()
            .map(|path| WidePath::from(path.as_path()))
            .collect(),
    };
    instance::claim(&instance::name(own_folder().as_deref())?, &request)
}
