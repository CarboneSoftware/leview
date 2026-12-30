//! Leview without windows (decision 0016). Until the user turns it off, it starts with Windows, shows nothing, and goes
//! on after its last window closes, so that the next file opens sooner.

use std::io;
use std::sync::Arc;

use futures_channel::mpsc::unbounded;
use gpui::{App, AppContext, Global};
use leview_core::settings::{self, Settings};
use leview_core::trace;
use leview_win::{background, startup};

use crate::app::{self, Underway};
use crate::preferences::{Preferences, data_folder};
use crate::workers::Spare;

/// Who tells Windows whether to start Leview with the user. The tests use another one.
#[derive(Clone)]
pub struct Startup(pub Arc<dyn Fn(bool) -> io::Result<()> + Send + Sync>);

impl Startup {
    pub fn windows() -> Self {
        Self(Arc::new(startup::set))
    }
}

/// What Windows could not be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NotAdded,
    NotRemoved,
}

#[derive(Default)]
pub struct Background {
    /// Nothing in a Leview that is not that of the user, which never starts with Windows.
    startup: Option<Startup>,
    is_telling: bool,
    trouble: Option<Trouble>,
    /// The installer needs the program to end, so it does not go on without windows until the next start.
    has_left: bool,
    /// Later processes do not find this one, so it would be of no use without windows.
    is_unreachable: bool,
    /// The worker that waits for the next image while the program is in the background.
    spare: Option<Arc<Spare>>,
}

impl Global for Background {}

/// Whether the program goes on without windows. While it does, a worker waits for the next image. Not while nobody knows
/// what the user wants, who may have turned it off.
pub fn is_on(cx: &App) -> bool {
    let this = cx.global::<Background>();
    !this.has_left
        && !this.is_unreachable
        && Preferences::are_known(cx)
        && Preferences::of(cx).background
}

pub fn trouble(cx: &App) -> Option<Trouble> {
    cx.global::<Background>().trouble
}

/// Whether the user wants it, for a process that would show nothing. Yes if they have never chosen, and no if what they
/// chose cannot be read. It reads the
/// disk, so it is for before there is an interface.
pub fn is_wanted() -> bool {
    data_folder()
        .and_then(|folder| Settings::read(&folder.join(settings::FILE)).ok())
        .is_some_and(|read| read.settings.background)
}

/// Follows the setting, from the start of the program. `is_reachable` if later processes hand their files to this one.
pub fn start(startup: Option<Startup>, spare: Arc<Spare>, is_reachable: bool, cx: &mut App) {
    let this = cx.global_mut::<Background>();
    this.startup = startup;
    this.spare = Some(spare);
    this.is_unreachable = !is_reachable;
    let (sender, mut asked) = unbounded();
    // While it is off, there is always a window that the installer can close.
    let mut sender = Some(sender);
    let mut listen = move |cx: &mut App| {
        follow(cx);
        if is_on(cx)
            && let Some(sender) = sender.take()
        {
            let listening = background::listen(move || {
                // If nobody receives it, the program is ending.
                let _ = sender.unbounded_send(());
            });
            if let Err(error) = listening {
                trace::failure("background_failed", &error);
            }
        }
    };
    listen(cx);
    cx.observe_global::<Preferences>(listen).detach();
    cx.spawn(async move |cx| {
        while asked.recv().await.is_ok() {
            cx.update(leave);
        }
    })
    .detach();
}

/// Has the spare worker, or ends it. It waits for nothing.
fn follow(cx: &App) {
    if let Some(spare) = &cx.global::<Background>().spare {
        spare.keep(is_on(cx));
    }
}

/// The program is ending, and so is what it had ready.
pub fn end(cx: &mut App) {
    cx.global_mut::<Background>().has_left = true;
    follow(cx);
}

/// Somebody needs the program to end. It does if it has no windows, or when the user closes them.
pub fn leave(cx: &mut App) {
    trace::event("background_left");
    end(cx);
    app::end_without_windows(cx);
}

/// The user turns it on or off.
pub fn choose(on: bool, cx: &mut App) {
    cx.global_mut::<Background>().has_left = false;
    Preferences::change(cx, |settings| settings.background = on);
    tell_windows(cx);
}

/// Tells Windows what the user has chosen, one thing at a time, so that the last one is what stays.
fn tell_windows(cx: &mut App) {
    let this = cx.global_mut::<Background>();
    let Some(Startup(tell)) = this.startup.clone().filter(|_| !this.is_telling) else {
        return;
    };
    this.is_telling = true;
    // The user may close the last window at once.
    let underway = Underway::new(cx);
    cx.spawn(async move |cx| {
        loop {
            let on = cx.update(|cx| Preferences::of(cx).background);
            let tell = tell.clone();
            let told = cx.background_spawn(async move { tell(on) }).await;
            let is_last = cx.update(|cx| {
                if Preferences::of(cx).background != on {
                    return false;
                }
                let this = cx.global_mut::<Background>();
                this.is_telling = false;
                this.trouble = told.err().map(|error| {
                    trace::failure("startup_failed", &error);
                    if on {
                        Trouble::NotAdded
                    } else {
                        Trouble::NotRemoved
                    }
                });
                cx.refresh_windows();
                true
            });
            if is_last {
                break;
            }
        }
        drop(underway);
    })
    .detach();
}

#[cfg(test)]
pub mod testing {
    use std::sync::{Mutex, PoisonError};

    use super::*;

    /// What Windows has been told, and whether it accepts it.
    #[derive(Default)]
    pub struct FakeStartup {
        pub told: Vec<bool>,
        pub is_locked: bool,
    }

    pub fn use_fake_startup(cx: &mut App) -> Arc<Mutex<FakeStartup>> {
        let fake = Arc::<Mutex<FakeStartup>>::default();
        let told = fake.clone();
        cx.global_mut::<Background>().startup = Some(Startup(Arc::new(move |on| {
            let mut fake = told.lock().unwrap_or_else(PoisonError::into_inner);
            if fake.is_locked {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            fake.told.push(on);
            Ok(())
        })));
        fake
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use leview_win::sandbox::Sandbox;

    use super::testing::use_fake_startup;
    use super::*;
    use crate::i18n::Language;
    use crate::preferences::testing::{late, unread};
    use crate::workers::ImageWorker;

    #[gpui::test]
    fn windows_is_told_only_what_the_user_chooses(cx: &mut TestAppContext) {
        let fake = cx.update(|cx| {
            app::init(Language::English, cx);
            assert!(is_on(cx));
            Preferences::change(cx, |settings| settings.background = false);
            assert!(!is_on(cx));
            use_fake_startup(cx)
        });
        let told = || std::mem::take(&mut fake.lock().unwrap().told);
        // Such as what the file says, which is from another start.
        cx.update(|cx| Preferences::change(cx, |settings| settings.background = true));
        cx.run_until_parked();
        assert!(cx.update(|cx| is_on(cx)));
        assert!(told().is_empty());

        cx.update(|cx| choose(false, cx));
        cx.run_until_parked();
        assert_eq!(told(), [false]);
        // Before Windows has answered to the first one.
        cx.update(|cx| {
            choose(true, cx);
            choose(false, cx);
            choose(true, cx);
        });
        cx.run_until_parked();
        assert_eq!(told().last(), Some(&true));
        assert!(!cx.update(|cx| Underway::is_anything(cx)));

        fake.lock().unwrap().is_locked = true;
        for (on, expected) in [(false, Trouble::NotRemoved), (true, Trouble::NotAdded)] {
            cx.update(|cx| choose(on, cx));
            cx.run_until_parked();
            let found = cx.update(|cx| (Preferences::of(cx).background, trouble(cx)));
            assert_eq!(found, (on, Some(expected)));
        }
        fake.lock().unwrap().is_locked = false;
        cx.update(|cx| choose(false, cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| trouble(cx)), None);
    }

    #[gpui::test]
    fn a_worker_waits_only_while_it_goes_on_without_windows(cx: &mut TestAppContext) {
        // There is no such program, so no process starts.
        let new_spare = || {
            Arc::new(Spare::new(|| {
                ImageWorker::spare("none.exe".into(), Sandbox::new(false))
            }))
        };
        let spare = new_spare();
        cx.update(|cx| {
            app::init(Language::English, cx);
            start(None, spare.clone(), true, cx);
        });
        assert!(spare.is_kept(), "it is on until the user turns it off");
        let choose_now = |on: bool, cx: &mut TestAppContext| {
            cx.update(|cx| choose(on, cx));
            cx.run_until_parked();
        };
        for on in [false, true, false, true] {
            choose_now(on, cx);
            assert_eq!(spare.is_kept(), on);
        }
        // Another setting changes nothing, also once the installer has asked it to leave.
        cx.update(leave);
        assert!(!spare.is_kept());
        cx.update(|cx| Preferences::change(cx, |settings| settings.volume = 10));
        cx.run_until_parked();
        assert!(!spare.is_kept());
        choose_now(true, cx);
        assert!(spare.is_kept());
        cx.update(app::end);
        assert!(!spare.is_kept());

        // One that later processes do not find.
        let unreachable = new_spare();
        cx.update(|cx| start(None, unreachable.clone(), false, cx));
        choose_now(true, cx);
        assert!(!unreachable.is_kept());
    }

    /// They may have turned it off.
    #[gpui::test]
    fn it_is_off_while_nobody_knows_what_the_user_wants(cx: &mut TestAppContext) {
        let settings = cx.update(|cx| {
            app::init(Language::English, cx);
            late(cx)
        });
        assert!(!cx.update(|cx| is_on(cx)));
        settings.send(Settings::default()).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|cx| is_on(cx)));
        cx.update(unread);
        assert!(!cx.update(|cx| is_on(cx)));
    }

    /// One with a data folder of its own, such as those of the tests.
    #[gpui::test]
    fn a_leview_that_is_not_of_the_user_tells_windows_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| {
            app::init(Language::English, cx);
            choose(true, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(is_on(cx) && !Underway::is_anything(cx));
            assert_eq!(trouble(cx), None);
        });
    }
}
