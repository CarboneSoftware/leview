//! New versions of Leview (FR-43): once a day it asks whether there is one, says it without getting in the way, and installs it
//! when the user wants. Every window is asked first about what it has not saved.

mod github;
pub mod notice;
mod verify;

use std::fmt::Display;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use futures_channel::oneshot;
use gpui::{AnyWindowHandle, App, Global, Subscription, Task, WindowHandle};
use leview_core::reopen::{self, Reopened};
use leview_core::trace;
use leview_core::update::{Version, is_due};

use crate::activation::Activation;
use crate::app::{self, Underway};
use crate::preferences::{IS_TRIAL, Preferences, data_folder, own_folder};
use crate::windows::file_notice::Said;
use crate::windows::media::MediaWindow;

/// The folder of the installers, in that of the data of Leview.
const FOLDER: &str = "updates";
/// How long it waits after the start, which has other things to do.
const REST: Duration = Duration::from_secs(3);
/// Time between two looks at whether a day has passed.
const STEP: Duration = Duration::from_secs(60 * 60);
/// How long what is being done with the files has to end before Leview does.
const PATIENCE: Duration = Duration::from_secs(10);
const PATIENCE_STEP: Duration = Duration::from_millis(50);
/// An older list of windows is of an update that nobody finished.
const LIST_LIFE: Duration = Duration::from_secs(10 * 60);
/// The installer goes on for a moment after it has opened Leview.
const CLEANINGS: usize = 10;
const CLEANING_STEP: Duration = Duration::from_secs(3);

/// The version of this program.
pub fn current() -> Version {
    // The tests make sure that it is one.
    Version::parse(env!("LEVIEW_VERSION")).unwrap_or_default()
}

/// Why there is no update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is no connection, or the answer was not of use.
    Unreachable,
    /// It is not what the maintainer signed.
    Discarded,
    /// The installer did not do it.
    NotInstalled,
}

impl Trouble {
    /// The key of what is said to the user.
    pub fn text(self) -> &'static str {
        match self {
            Self::Unreachable => "update-failed",
            Self::Discarded => "update-discarded",
            Self::NotInstalled => "update-not-installed",
        }
    }

    /// `why` goes only to the trace.
    fn unreachable(why: impl Display) -> Self {
        trace::failure("update_unreachable", &why);
        Self::Unreachable
    }

    fn discarded(why: impl Display) -> Self {
        trace::failure("update_discarded", &why);
        Self::Discarded
    }

    fn not_installed(why: impl Display) -> Self {
        trace::failure("update_not_installed", &why);
        Self::NotInstalled
    }
}

/// An installer that has been checked. While this value lives, nobody can change its file.
pub struct Package {
    version: Version,
    path: PathBuf,
    _file: Option<File>,
}

/// How a download goes.
pub enum News {
    Percent(u8),
    Done(Result<Arc<Package>, Trouble>),
}

pub type Answer<T> = oneshot::Receiver<Result<T, Trouble>>;

/// Who gives the updates. The tests use another one.
pub trait Source {
    /// Whether it can be asked without the user.
    fn is_automatic(&self) -> bool;
    fn latest(&self) -> Answer<Version>;
    fn fetch(&self, version: Version) -> UnboundedReceiver<News>;
    /// Starts the installer, which opens these windows again when it ends.
    fn install(&self, package: Arc<Package>, windows: Vec<Reopened>) -> Answer<()>;
    /// Writes them down again, because there are more. The installer reads nothing until Leview has ended.
    fn remember(&self, windows: Vec<Reopened>) -> Answer<()>;
    /// Milliseconds since 1970.
    fn now(&self) -> u64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        now.map_or(0, |now| now.as_millis() as u64)
    }
}

/// Before the program says otherwise, nobody gives any.
struct Nobody;

impl Source for Nobody {
    fn is_automatic(&self) -> bool {
        false
    }

    fn latest(&self) -> Answer<Version> {
        oneshot::channel().1
    }

    fn fetch(&self, _: Version) -> UnboundedReceiver<News> {
        unbounded().1
    }

    fn install(&self, _: Arc<Package>, _: Vec<Reopened>) -> Answer<()> {
        oneshot::channel().1
    }

    fn remember(&self, _: Vec<Reopened>) -> Answer<()> {
        oneshot::channel().1
    }
}

/// An answer from a thread of its own, because the network may take its time.
fn in_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Trouble> + Send + 'static,
) -> Answer<T> {
    let (sender, answer) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is a failure.
    let _ = thread::Builder::new()
        .name("update".to_owned())
        .spawn(move || sender.send(work()));
    answer
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    /// It is asking whether there is a new version.
    Checking { by_user: bool },
    /// With the part that has arrived, in percent.
    Downloading(Version, u8),
    /// The installer is ready. The windows are being asked about what they have not saved.
    Asking(Version),
    /// The installer is about to start, and Leview to end.
    Installing(Version),
}

/// What came of the last question that the user made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    UpToDate,
    Failed,
}

/// What a window says when Leview wants to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Yes,
    /// Something in it has to end, or the user has to answer.
    NotYet,
    /// Something went wrong in it, and the user has to see that before anything else.
    NotNow,
}

/// There is only one for all the windows.
pub struct Updates {
    source: Rc<dyn Source>,
    stage: Stage,
    checked: Option<Checked>,
    /// The last check of this run, whoever asked for it, had no answer.
    is_unanswered: bool,
    trouble: Option<Trouble>,
    ready: Option<Arc<Package>>,
    /// The window where the user accepted it.
    accepted_in: Option<AnyWindowHandle>,
    work: Task<()>,
    /// Of the window that is being asked.
    following: Vec<Subscription>,
    /// The windows that have been written down to be opened again. Leview ends as soon as the installer starts.
    taken: Option<Vec<AnyWindowHandle>>,
}

impl Global for Updates {}

impl Default for Updates {
    fn default() -> Self {
        Self::new(Rc::new(Nobody))
    }
}

impl Updates {
    pub fn new(source: Rc<dyn Source>) -> Self {
        Self {
            source,
            stage: Stage::Idle,
            checked: None,
            is_unanswered: false,
            trouble: None,
            ready: None,
            accepted_in: None,
            work: Task::ready(()),
            following: Vec::new(),
            taken: None,
        }
    }

    /// Those of the program. One with a data folder of its own, such as those of the tests, asks only when the user does,
    /// unless it has a server of its own too.
    pub fn of_user() -> Self {
        let is_automatic = IS_TRIAL || own_folder().is_none();
        match (github::GitHub::of_program(), data_folder()) {
            (Some(github), Some(data)) => {
                Self::new(Rc::new(github::Program::new(github, data, is_automatic)))
            }
            _ => Self::default(),
        }
    }

    pub fn stage(cx: &App) -> Stage {
        cx.global::<Self>().stage
    }

    pub fn checked(cx: &App) -> Option<Checked> {
        cx.global::<Self>().checked
    }

    pub fn trouble(cx: &App) -> Option<Trouble> {
        cx.global::<Self>().trouble
    }

    /// Whether it is too late to open anything here: whoever brings a file has to open it.
    pub fn is_leaving(cx: &App) -> bool {
        cx.global::<Self>().taken.is_some()
    }

    /// When it last asked. Nothing if it had no answer, as far as this run knows.
    pub fn last_check(cx: &App) -> Option<u64> {
        let last = Preferences::of(cx).last_update_check;
        last.filter(|_| !cx.global::<Self>().is_unanswered)
    }

    /// Milliseconds since 1970.
    pub fn now(cx: &App) -> u64 {
        cx.global::<Self>().source.now()
    }

    /// The newest version, if it is newer than this one.
    pub fn available(cx: &App) -> Option<Version> {
        let newest = Preferences::of(cx).available_update;
        newest.filter(|version| *version > current())
    }

    /// The same, if the user wants to be told about it.
    pub fn announced(cx: &App) -> Option<Version> {
        let settings = Preferences::of(cx);
        Self::available(cx)
            .filter(|version| settings.update_check && settings.dismissed_update != Some(*version))
    }

    fn set(cx: &mut App, change: impl FnOnce(&mut Self)) {
        change(cx.global_mut::<Self>());
        cx.refresh_windows();
    }
}

/// Follows the days while Leview is in use. `after_update` if the installer has opened it.
pub fn start(after_update: bool, cx: &mut App) {
    clean();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REST).await;
        // They may be on a slow disk.
        while cx.update(|cx| Preferences::are_coming(cx)) {
            cx.background_executor().timer(REST).await;
        }
        cx.update(|cx| look_back(after_update, cx));
        loop {
            cx.update(check_if_due);
            cx.background_executor().timer(STEP).await;
        }
    })
    .detach();
}

/// Forgets the versions that are not new any more, and says if the installer did not do its work.
fn look_back(after_update: bool, cx: &mut App) {
    Preferences::change(cx, |settings| {
        for version in [
            &mut settings.available_update,
            &mut settings.dismissed_update,
        ] {
            *version = version.filter(|version| *version > current());
        }
    });
    if after_update && Updates::available(cx).is_some() {
        fail(Trouble::not_installed("the version is the same"), cx);
    }
}

/// Deletes what an update has left, without waiting for it.
fn clean() {
    let Some(data) = data_folder() else {
        return;
    };
    let started = SystemTime::now();
    // If there is no thread, the next start does it.
    let _ = thread::Builder::new()
        .name("update files".to_owned())
        .spawn(move || {
            for _ in 0..CLEANINGS {
                if clean_once(&data, started) {
                    return;
                }
                thread::sleep(CLEANING_STEP);
            }
        });
}

/// Deletes the installers from before that moment, and the list of windows that nobody came for. It says whether nothing is
/// left.
fn clean_once(data: &Path, started: SystemTime) -> bool {
    let is_from_before = |path: &Path, age: Duration| {
        let written = fs::metadata(path).and_then(|file| file.modified());
        written.is_ok_and(|written| written + age < started)
    };
    let list = data.join(reopen::FILE);
    if is_from_before(&list, LIST_LIFE) {
        let _ = fs::remove_file(&list);
    }
    let files = fs::read_dir(data.join(FOLDER));
    let files = files.into_iter().flatten().filter_map(Result::ok);
    let old = files.map(|file| file.path());
    let old = old.filter(|path| path.is_file() && is_from_before(path, Duration::ZERO));
    let mut is_clean = true;
    for path in old {
        is_clean &= fs::remove_file(path).is_ok();
    }
    is_clean
}

/// Asks if the user wants it and a day has passed.
pub fn check_if_due(cx: &mut App) {
    let updates = cx.global::<Updates>();
    let settings = Preferences::of(cx);
    let is_free = updates.stage == Stage::Idle && updates.source.is_automatic();
    // If nobody knows what the user had chosen, it may be not to connect.
    let is_wanted = settings.update_check && Preferences::are_known(cx);
    if is_free && is_wanted && is_due(settings.last_update_check, updates.source.now()) {
        check(false, cx);
    }
}

/// Asks whether there is a new version.
pub fn check(by_user: bool, cx: &mut App) {
    match Updates::stage(cx) {
        Stage::Idle => {}
        Stage::Checking { .. } if by_user => {
            return Updates::set(cx, |updates| updates.stage = Stage::Checking { by_user });
        }
        _ => return,
    }
    let (source, now) = {
        let source = cx.global::<Updates>().source.clone();
        let now = source.now();
        (source, now)
    };
    // Also if there is no answer, so that it is never asked for twice in a day.
    Preferences::change(cx, |settings| settings.last_update_check = Some(now));
    let answer = source.latest();
    let work = cx.spawn(async move |cx| {
        let answer = answer.await.unwrap_or(Err(Trouble::Unreachable));
        cx.update(|cx| know(answer, cx));
    });
    Updates::set(cx, |updates| {
        updates.stage = Stage::Checking { by_user };
        (updates.checked, updates.trouble) = (None, None);
        updates.work = work;
    });
}

fn know(answer: Result<Version, Trouble>, cx: &mut App) {
    let by_user = Updates::stage(cx) == Stage::Checking { by_user: true };
    trace::event("update_checked");
    let newest = answer.ok();
    if let Some(newest) = newest {
        let newer = Some(newest).filter(|newest| *newest > current());
        Preferences::change(cx, |settings| settings.available_update = newer);
    }
    Updates::set(cx, |updates| {
        updates.stage = Stage::Idle;
        updates.is_unanswered = newest.is_none();
        updates.checked = by_user.then_some(match newest {
            Some(_) => Checked::UpToDate,
            None => Checked::Failed,
        });
        updates
            .ready
            .take_if(|ready| Some(ready.version) != newest && newest.is_some());
    });
}

/// The user does not want to be told about this version any more.
pub fn dismiss(cx: &mut App) {
    let available = Updates::available(cx);
    Preferences::change(cx, |settings| settings.dismissed_update = available);
    cx.refresh_windows();
}

/// Downloads the new version, checks it and installs it, because the user has asked for it in that window.
pub fn accept(window: AnyWindowHandle, cx: &mut App) {
    if matches!(Updates::stage(cx), Stage::Asking(_)) {
        return ask_again(cx);
    }
    // What is known is enough, although it is asking again.
    let is_free = matches!(Updates::stage(cx), Stage::Idle | Stage::Checking { .. });
    let Some(version) = Updates::available(cx).filter(|_| is_free) else {
        return;
    };
    // Later, because the window where it was accepted is calling.
    cx.defer(|cx| {
        for window in media_windows(cx) {
            let _ = window.update(cx, |media, _, cx| media.forget_troubles(cx));
        }
    });
    let updates = cx.global::<Updates>();
    let is_ready = updates
        .ready
        .as_ref()
        .is_some_and(|ready| ready.version == version);
    if is_ready {
        Updates::set(cx, |updates| {
            updates.trouble = None;
            updates.accepted_in = Some(window);
        });
        return ask_windows(version, cx);
    }
    let mut news = updates.source.fetch(version);
    let work = cx.spawn(async move |cx| {
        loop {
            match news.recv().await {
                Ok(News::Percent(percent)) => cx.update(|cx| {
                    Updates::set(cx, |updates| {
                        updates.stage = Stage::Downloading(version, percent);
                    });
                }),
                Ok(News::Done(Ok(package))) => {
                    return cx.update(|cx| {
                        cx.global_mut::<Updates>().ready = Some(package);
                        ask_windows(version, cx);
                    });
                }
                Ok(News::Done(Err(trouble))) => return cx.update(|cx| fail(trouble, cx)),
                Err(_) => return cx.update(|cx| fail(Trouble::Unreachable, cx)),
            }
        }
    });
    Updates::set(cx, |updates| {
        updates.stage = Stage::Downloading(version, 0);
        updates.trouble = None;
        updates.accepted_in = Some(window);
        updates.work = work;
    });
}

/// There is no update for now, and the user is told why where it was asked for.
fn fail(trouble: Trouble, cx: &mut App) {
    let mut accepted_in = None;
    Updates::set(cx, |updates| {
        updates.stage = Stage::Idle;
        updates.trouble = Some(trouble);
        updates.following.clear();
        updates.taken = None;
        accepted_in = updates.accepted_in.take();
    });
    Activation::hold(cx);
    // Later, because a window may be calling.
    cx.defer(move |cx| {
        let windows = media_windows(cx);
        for window in &windows {
            let _ = window.update(cx, |media, window, cx| media.end_update(window, cx));
        }
        let window = match accepted_in.filter(|window| cx.windows().contains(window)) {
            // The settings say it themselves.
            Some(window) => window.downcast(),
            None => windows.last().copied(),
        };
        if let Some(window) = window {
            let said = Some(Said::NotUpdated(trouble));
            let _ = window.update(cx, |media, _, cx| media.say(said, cx));
        }
    });
}

/// Those that can have something that is not saved, the one in front the last one.
fn media_windows(cx: &App) -> Vec<WindowHandle<MediaWindow>> {
    in_order(cx)
        .into_iter()
        .filter_map(|window| window.downcast())
        .collect()
}

/// All the windows, the one in front the last one.
fn in_order(cx: &App) -> Vec<AnyWindowHandle> {
    let mut windows = cx.windows();
    if let Some(stack) = cx.window_stack() {
        // Those that Windows does not say go behind.
        let place = |window: &AnyWindowHandle| stack.iter().position(|other| other == window);
        windows.sort_by_key(|window| std::cmp::Reverse(place(window).unwrap_or(usize::MAX)));
    }
    windows
}

fn ask_windows(version: Version, cx: &mut App) {
    Updates::set(cx, |updates| updates.stage = Stage::Asking(version));
    go_on(cx);
}

/// Goes on with the update if every window can close. Otherwise one of them asks the user, and it is called again when
/// something changes in it.
fn go_on(cx: &mut App) {
    // Later, because a window may be calling.
    cx.defer(|cx| {
        if let Stage::Asking(version) = Updates::stage(cx)
            && can_all_close(version, cx)
        {
            install(version, cx);
        }
    });
}

/// Asks every window. If one cannot close, it is followed, or the update is left for another moment.
fn can_all_close(version: Version, cx: &mut App) -> bool {
    cx.global_mut::<Updates>().following.clear();
    // The one in front is where the user is.
    for handle in media_windows(cx).into_iter().rev() {
        let ready = handle.update(cx, |media, window, cx| {
            media.can_close_to_update(version, window, cx)
        });
        // One that is gone has nothing.
        match ready.unwrap_or(Ready::Yes) {
            Ready::Yes => continue,
            Ready::NotNow => {
                trace::event("update_put_off");
                give_up(cx);
            }
            Ready::NotYet => {
                if let Ok(media) = handle.entity(cx) {
                    let mut following = vec![
                        cx.observe(&media, |_, cx| go_on(cx)),
                        cx.observe_release(&media, |_, cx| go_on(cx)),
                    ];
                    following.extend(MediaWindow::follow_work(&media, go_on, cx));
                    cx.global_mut::<Updates>().following = following;
                }
            }
        }
        return false;
    }
    true
}

/// Shows again what the user has to answer.
fn ask_again(cx: &mut App) {
    cx.defer(|cx| {
        for window in media_windows(cx) {
            let _ = window.update(cx, |media, window, cx| media.ask_again(window, cx));
        }
        go_on(cx);
    });
}

/// The user leaves the update for another moment. The installer is kept until Leview ends.
pub fn leave_for_later(cx: &mut App) {
    if matches!(Updates::stage(cx), Stage::Asking(_)) {
        give_up(cx);
    }
}

/// Everything goes on as it was before the user accepted.
fn give_up(cx: &mut App) {
    Updates::set(cx, |updates| {
        updates.stage = Stage::Idle;
        updates.following.clear();
        updates.taken = None;
    });
    Activation::hold(cx);
    cx.defer(|cx| {
        for window in media_windows(cx) {
            let _ = window.update(cx, |media, window, cx| media.end_update(window, cx));
        }
    });
}

/// Whether every window waits for the end, and so does each one that opens from now on: see [`cover`].
pub fn is_installing(cx: &App) -> bool {
    matches!(Updates::stage(cx), Stage::Installing(_))
}

/// From here on, nobody can change anything in the windows.
fn cover(cx: &mut App) {
    for window in media_windows(cx) {
        let _ = window.update(cx, |media, window, cx| media.wait_for_update(window, cx));
    }
}

/// How to open every window again, with which ones they are.
fn write_down(cx: &mut App) -> Vec<Reopened> {
    let windows = in_order(cx);
    let list = windows
        .iter()
        .filter_map(|window| app::as_it_is(*window, cx));
    let list = list.collect();
    cx.global_mut::<Updates>().taken = Some(windows);
    list
}

/// Looks at the windows once more, because others may have opened, or something may have gone wrong, since they were asked.
/// It gives how to open them again, unless the user is asked something first.
fn take_windows(version: Version, cx: &mut App) -> Option<Vec<Reopened>> {
    if can_all_close(version, cx) {
        cover(cx);
        return Some(write_down(cx));
    }
    // If it has not been left for another moment, one of them asks. The others go on as they were until it is answered.
    if is_installing(cx) {
        Updates::set(cx, |updates| updates.stage = Stage::Asking(version));
        Activation::hold(cx);
        for window in media_windows(cx) {
            let _ = window.update(cx, |media, window, cx| media.uncover(window, cx));
        }
    }
    None
}

/// Whether there is a window that is not written down.
fn has_more_windows(cx: &App) -> bool {
    let taken = cx.global::<Updates>().taken.as_deref();
    let is_new = |window| !taken.unwrap_or_default().contains(window);
    cx.windows().iter().any(is_new)
}

/// Nothing is left to save.
fn install(version: Version, cx: &mut App) {
    let updates = cx.global::<Updates>();
    let Some(package) = updates.ready.clone() else {
        return fail(Trouble::NotInstalled, cx);
    };
    let source = updates.source.clone();
    cover(cx);
    let work = cx.spawn(async move |cx| {
        // A copy, a frame or something else may still be on its way to the disk, and a file on its way to a window. Once
        // nothing is, File Explorer gives its files to another process.
        let mut left = PATIENCE;
        let taken = loop {
            let taken = cx.update(|cx| {
                let is_quiet = !Underway::is_anything(cx) && Activation::release(cx);
                is_quiet.then(|| take_windows(version, cx))
            });
            if let Some(taken) = taken {
                break taken;
            }
            if left.is_zero() {
                let trouble = Trouble::not_installed("something is still being done");
                return cx.update(|cx| fail(trouble, cx));
            }
            cx.background_executor().timer(PATIENCE_STEP).await;
            left = left.saturating_sub(PATIENCE_STEP);
        };
        let Some(windows) = taken else {
            return;
        };
        let started = source.install(package, windows).await;
        if let Err(trouble) = started.unwrap_or(Err(Trouble::NotInstalled)) {
            return cx.update(|cx| fail(trouble, cx));
        }
        // The user may have been choosing a file.
        while let Some(windows) = cx.update(|cx| has_more_windows(cx).then(|| write_down(cx))) {
            // If it cannot be written, the list of before is still there.
            let _ = source.remember(windows).await;
        }
        cx.update(|cx| {
            trace::event("update_installing");
            app::end(cx);
        });
    });
    Updates::set(cx, |updates| {
        updates.stage = Stage::Installing(version);
        updates.work = work;
    });
}

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;
