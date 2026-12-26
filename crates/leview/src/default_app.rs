//! What every window knows about which formats open with Leview. Windows does not tell when it changes, so it is
//! asked again when the user comes back.

use std::io;
use std::sync::Arc;

use gpui::{App, AppContext, Global, Task};
use leview_core::formats::{FORMATS, Family};
use leview_core::trace;
use leview_win::default_app::{self, Defaults, Page};

/// Who asks Windows. The tests use another one.
#[derive(Clone)]
pub struct Tools {
    pub read: Arc<dyn Fn() -> io::Result<Defaults> + Send + Sync>,
    pub open_settings: Arc<dyn Fn(Page) -> io::Result<()> + Send + Sync>,
}

impl Tools {
    pub fn windows() -> Self {
        Self {
            read: Arc::new(default_app::read),
            open_settings: Arc::new(default_app::open_settings),
        }
    }
}

/// The formats of a family that open with Leview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub ours: usize,
    pub all: usize,
}

impl Share {
    pub fn is_everything(self) -> bool {
        self.ours == self.all
    }
}

/// The name of each format of a family, and whether it opens with Leview.
pub fn formats(defaults: &Defaults, family: Family) -> Vec<(&'static str, bool)> {
    FORMATS
        .iter()
        .zip(&defaults.ours)
        .filter(|(format, _)| format.family == family)
        .map(|(format, ours)| (format.name, *ours))
        .collect()
}

pub fn share(defaults: &Defaults, family: Family) -> Share {
    let formats = formats(defaults, family);
    Share {
        ours: formats.iter().filter(|(_, ours)| *ours).count(),
        all: formats.len(),
    }
}

pub fn is_everything(defaults: &Defaults) -> bool {
    defaults.ours.iter().all(|ours| *ours)
}

/// The last answer of Windows. Whoever shows it observes this global.
#[derive(Default)]
pub struct DefaultApp {
    /// Without them, nothing is asked.
    tools: Option<Tools>,
    known: Option<Defaults>,
    /// Whether Windows has answered at least once, although it was an error.
    has_answered: bool,
    asking: Option<Task<()>>,
}

impl Global for DefaultApp {}

impl DefaultApp {
    pub fn new(tools: Tools) -> Self {
        Self {
            tools: Some(tools),
            ..Self::default()
        }
    }

    pub fn known(cx: &App) -> Option<&Defaults> {
        cx.global::<Self>().known.as_ref()
    }

    /// Whether there is a question without an answer.
    pub fn is_asking(cx: &App) -> bool {
        cx.global::<Self>().asking.is_some()
    }

    /// Asks once, for those that only need to know how it was.
    pub fn ask_once(cx: &mut App) {
        let this = cx.global::<Self>();
        if !this.has_answered && this.asking.is_none() {
            Self::ask(cx);
        }
    }

    /// Asks again. An earlier question that has no answer yet is forgotten.
    pub fn ask(cx: &mut App) {
        let Some(Tools { read, .. }) = cx.global::<Self>().tools.clone() else {
            return;
        };
        let answer = cx.background_spawn(async move { read() });
        let asking = cx.spawn(async move |cx| {
            let answer = answer.await;
            cx.update(|cx| {
                let this = cx.global_mut::<Self>();
                this.asking = None;
                this.has_answered = true;
                match answer {
                    Ok(defaults) => this.known = Some(defaults),
                    Err(error) => trace::failure("defaults_failed", &error),
                }
            });
        });
        cx.global_mut::<Self>().asking = Some(asking);
    }

    /// Opens the page of Windows Settings where the user can choose Leview.
    pub fn open_settings(cx: &App) {
        let this = cx.global::<Self>();
        let page = Self::page(cx);
        if let Some(Tools { open_settings, .. }) = this.tools.clone() {
            cx.background_spawn(async move {
                if let Err(error) = open_settings(page) {
                    trace::failure("settings_page_failed", &error);
                }
            })
            .detach();
        }
    }

    pub fn page(cx: &App) -> Page {
        Self::known(cx).map_or(Page::General, |defaults| defaults.page)
    }
}

#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use super::*;

    /// What Windows answers, which the test changes, and the pages that have been opened.
    #[derive(Clone)]
    pub struct FakeWindows {
        pub defaults: Arc<Mutex<Defaults>>,
        pub opened: Arc<Mutex<Vec<Page>>>,
    }

    impl FakeWindows {
        /// Another application opens everything.
        pub fn install(page: Page, cx: &mut App) -> Self {
            let this = Self {
                defaults: Arc::new(Mutex::new(Defaults {
                    ours: vec![false; FORMATS.len()],
                    is_registered: true,
                    page,
                })),
                opened: Arc::default(),
            };
            let (defaults, opened) = (this.defaults.clone(), this.opened.clone());
            cx.set_global(DefaultApp::new(Tools {
                read: Arc::new(move || Ok(defaults.lock().unwrap().clone())),
                open_settings: Arc::new(move |page| {
                    opened.lock().unwrap().push(page);
                    Ok(())
                }),
            }));
            this
        }

        /// The user chooses Leview for these formats, and another application for the rest.
        pub fn choose(&self, is_ours: impl Fn(Family, &str) -> bool) {
            let ours = FORMATS
                .iter()
                .map(|format| is_ours(format.family, format.name));
            self.defaults.lock().unwrap().ours = ours.collect();
        }
    }
}
