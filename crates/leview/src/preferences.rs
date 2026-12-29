//! The settings while Leview runs. They are read once, and written shortly after each change by a thread of
//! its own.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use std::{env, thread};

use futures_channel::oneshot;
use gpui::{App, Global};
use leview_core::settings::{self, Read, Settings};
use leview_core::trace;
use leview_win::sandbox::Sandbox;

use crate::appearance;

/// Changes closer than this, such as those of a slider, are written only once.
const REST: Duration = Duration::from_millis(400);
/// The longest wait for the last change to be written when Leview ends.
const LIMIT: Duration = Duration::from_secs(1);

/// What the settings were and what they are now. Only the difference counts, because the change may come
/// before what the file says.
#[derive(Clone, Copy)]
struct Change {
    before: Settings,
    after: Settings,
}

enum Task {
    Save(Change),
    Finish(Sender<()>),
}

/// The settings on their way from the disk.
pub struct Reading {
    settings: oneshot::Receiver<Settings>,
    tasks: Sender<Task>,
}

impl Reading {
    /// Starts to read them.
    pub fn start() -> Self {
        let (sender, settings) = oneshot::channel();
        let (tasks, received) = mpsc::channel();
        // If there is no thread, Leview works with the default ones.
        let _ = thread::Builder::new()
            .name("settings".to_owned())
            .spawn(move || {
                if let Some(folder) = data_folder() {
                    serve(&folder.join(settings::FILE), sender, &received);
                }
            });
        Self { settings, tasks }
    }

    /// Makes them those of the program. They have had the whole start of GPUI to arrive, so they are almost
    /// always here. If they are not, such as on a slow disk, the default ones are used until they come.
    pub fn apply(mut self, cx: &mut App) {
        let mut preferences = Preferences {
            tasks: Some(self.tasks),
            ..Preferences::default()
        };
        match self.settings.try_recv() {
            Ok(Some(settings)) => preferences.settings = settings,
            Ok(None) => {
                preferences.early = Some(Vec::new());
                cx.spawn(async move |cx| {
                    let settings = self.settings.await.ok();
                    cx.update(|cx| {
                        cx.global_mut::<Preferences>().arrive(settings);
                        appearance::apply(cx);
                        cx.refresh_windows();
                    });
                })
                .detach();
            }
            // They cannot be read. The thread has ended, so they are not written either.
            Err(oneshot::Canceled) => preferences.are_unread = true,
        }
        cx.set_global(preferences);
    }
}

/// The variable with another data folder, which also makes another instance of the program.
pub const DATA_FOLDER: &str = "LEVIEW_DATA_DIR";

/// Whether it is the one of `cargo xtask update-trial`, which touches nothing of the Leview of the user.
pub const IS_TRIAL: bool = cfg!(feature = "e2e");
/// Its data folder, if nobody gives it another one. Its uninstaller deletes it.
const TRIAL_FOLDER: &str = "Leview update trial";

/// Where the image workers run. One with a data folder of its own, such as those of the tests, has another one.
pub fn sandbox() -> Sandbox {
    Sandbox::new(own_folder().is_none())
}

/// The data folder, if it is not that of the user. Everything that there is only one of for each user, such as the
/// instance and what serves File Explorer, asks this.
pub fn own_folder() -> Option<PathBuf> {
    own_folder_of(IS_TRIAL, env::var_os(DATA_FOLDER), local_folder())
}

fn own_folder_of(
    is_trial: bool,
    given: Option<OsString>,
    local: Option<PathBuf>,
) -> Option<PathBuf> {
    if !is_trial {
        return given.map(PathBuf::from);
    }
    let given = given.filter(|folder| !folder.is_empty()).map(PathBuf::from);
    // Never nothing, which would be that of the user.
    let usual = || local.unwrap_or_else(env::temp_dir).join(TRIAL_FOLDER);
    Some(given.unwrap_or_else(usual))
}

fn local_folder() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Where Leview keeps its files.
pub fn data_folder() -> Option<PathBuf> {
    own_folder().or_else(|| Some(local_folder()?.join("Leview")))
}

fn serve(path: &std::path::Path, sender: oneshot::Sender<Settings>, tasks: &Receiver<Task>) {
    let Read {
        mut settings,
        is_damaged,
    } = match Settings::read(path) {
        Ok(read) => read,
        Err(error) => return trace::failure("settings_failed", &error),
    };
    let _ = sender.send(settings);
    let mut is_saved = !is_damaged;
    loop {
        let task = if is_saved {
            tasks.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            tasks.recv_timeout(REST)
        };
        if let Ok(Task::Save(Change { before, after })) = task {
            settings.follow(&before, &after);
            is_saved = false;
            continue;
        }
        if !is_saved {
            is_saved = true;
            if let Err(error) = settings.write(path) {
                trace::failure("settings_failed", &error);
            }
        }
        match task {
            Ok(Task::Finish(done)) => {
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct Preferences {
    settings: Settings,
    /// Until the settings arrive, what the user has changed meanwhile.
    early: Option<Vec<Change>>,
    /// The file could not be read, so nobody knows what the user had chosen.
    are_unread: bool,
    /// Nothing if they are not written.
    tasks: Option<Sender<Task>>,
}

impl Global for Preferences {}

impl Preferences {
    pub fn of(cx: &App) -> Settings {
        cx.global::<Self>().settings
    }

    /// Whether those of the file have not arrived yet.
    pub fn are_coming(cx: &App) -> bool {
        cx.global::<Self>().early.is_some()
    }

    /// Whether what the user had chosen is known, or that nothing was. Not if their file could not be read.
    pub fn are_known(cx: &App) -> bool {
        let this = cx.global::<Self>();
        this.early.is_none() && !this.are_unread
    }

    /// Takes those of the file, if it could be read, with what the user has changed.
    fn arrive(&mut self, settings: Option<Settings>) {
        let early = self.early.take().unwrap_or_default();
        self.are_unread = settings.is_none();
        if let Some(settings) = settings {
            self.settings = settings;
            for Change { before, after } in early {
                self.settings.follow(&before, &after);
            }
        }
    }

    /// Changes them for every window, and for the next time that Leview starts.
    pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
        let this = cx.global_mut::<Self>();
        let before = this.settings;
        change(&mut this.settings);
        let after = this.settings;
        if after != before {
            let change = Change { before, after };
            if let Some(early) = &mut this.early {
                early.push(change);
            }
            if let Some(tasks) = &this.tasks {
                let _ = tasks.send(Task::Save(change));
            }
            appearance::apply(cx);
        }
    }

    /// Waits until the last change is written. Call it when the program ends.
    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if let Some(tasks) = &self.tasks
            && tasks.send(Task::Finish(done)).is_ok()
        {
            let _ = wait.recv_timeout(LIMIT);
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// Settings that arrive when the test says.
    pub fn late(cx: &mut App) -> oneshot::Sender<Settings> {
        let (sender, settings) = oneshot::channel();
        let (tasks, _) = mpsc::channel();
        Reading { settings, tasks }.apply(cx);
        sender
    }

    /// Those of a file that cannot be read.
    pub fn unread(cx: &mut App) {
        let (_, settings) = oneshot::channel();
        let (tasks, _) = mpsc::channel();
        Reading { settings, tasks }.apply(cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use leview_core::settings::TimeDisplay;

    use super::*;
    use crate::app;
    use crate::i18n::Language;

    /// The one that the updates are tested with never has the data of the user, whoever starts it and however.
    #[test]
    fn a_trial_is_always_apart_from_the_leview_of_the_user() {
        let local = || Some(PathBuf::from(r"C:\Local"));
        let given = || Some(OsString::from(r"D:\Trial"));
        for is_trial in [false, true] {
            let folder = own_folder_of(is_trial, given(), local());
            assert_eq!(folder, Some(PathBuf::from(r"D:\Trial")));
        }
        assert_eq!(own_folder_of(false, None, local()), None);
        let usual = Some(PathBuf::from(r"C:\Local\Leview update trial"));
        assert_eq!(own_folder_of(true, None, local()), usual);
        assert_eq!(own_folder_of(true, Some(OsString::new()), local()), usual);
        assert!(own_folder_of(true, None, None).is_some());
    }

    /// The same in the build where it matters.
    #[cfg(feature = "e2e")]
    #[test]
    fn this_trial_has_nothing_of_the_user() {
        let of_user = local_folder().unwrap().join("Leview");
        let own = own_folder().unwrap();
        assert_ne!(own, of_user);
        assert_eq!(data_folder(), Some(own.clone()));
        let name = |folder| leview_win::instance::name(folder).unwrap();
        assert_ne!(name(Some(own.as_path())), name(None));
        assert_eq!(
            format!("{:?}", sandbox()),
            format!("{:?}", Sandbox::new(false))
        );
    }

    #[gpui::test]
    fn the_last_of_many_changes_is_written(cx: &mut TestAppContext) {
        let folder = env::temp_dir().join(format!("leview-preferences-{}", std::process::id()));
        let path = folder.join(settings::FILE);
        let mut settings = Settings::default();
        settings.time_display = TimeDisplay::Total;
        settings.write(&path).unwrap();

        let (sender, read) = oneshot::channel();
        let (tasks, received) = mpsc::channel();
        let reading = Reading {
            settings: read,
            tasks,
        };
        // The user changes something before the file is read.
        cx.update(|cx| {
            app::init(Language::English, cx);
            reading.apply(cx);
            assert!(Preferences::are_coming(cx));
            for volume in 0..=30 {
                Preferences::change(cx, |settings| settings.volume = volume);
            }
        });
        let file = path.clone();
        let thread = thread::spawn(move || serve(&file, sender, &received));
        cx.update(|cx| cx.global::<Preferences>().flush());
        cx.run_until_parked();

        settings.volume = 30;
        assert_eq!(Settings::read(&path).unwrap().settings, settings);
        cx.update(|cx| {
            assert!(!Preferences::are_coming(cx));
            assert_eq!(Preferences::of(cx), settings);
            cx.set_global(Preferences::default());
        });
        thread.join().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_replaced() {
        let folder = env::temp_dir().join(format!("leview-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(settings::FILE);
        std::fs::write(&path, "{\"volume\":").unwrap();
        let (sender, mut read) = oneshot::channel();
        let (tasks, received) = mpsc::channel();
        let file = path.clone();
        let thread = thread::spawn(move || serve(&file, sender, &received));
        let (done, wait) = mpsc::channel();
        tasks.send(Task::Finish(done)).unwrap();
        wait.recv().unwrap();
        assert_eq!(read.try_recv().unwrap(), Some(Settings::default()));
        let read = Settings::read(&path).unwrap();
        assert_eq!(
            (read.settings, read.is_damaged),
            (Settings::default(), false)
        );
        drop(tasks);
        thread.join().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn those_that_are_already_here_are_used_at_once(cx: &mut TestAppContext) {
        let (sender, settings) = oneshot::channel();
        let (tasks, _) = mpsc::channel();
        let mut quiet = Settings::default();
        quiet.volume = 5;
        sender.send(quiet).unwrap();
        cx.update(|cx| {
            Reading { settings, tasks }.apply(cx);
            assert!(!Preferences::are_coming(cx));
            assert_eq!(Preferences::of(cx), quiet);
        });
    }
}
