//! What happens in the whole program: its start and the requests to open files.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::time::Instant;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, Global, KeyBinding, WindowHandle, actions};
use leview_core::trace;
use leview_win::instance::Listener;

use crate::i18n::{Language, Texts};
use crate::opening::{FolderSource, Opening, Sources};
use crate::player::{self, Pointer};
use crate::preferences::{Preferences, Reading};
use crate::ui::frame::bring_to_front;
use crate::ui::tokens::{Mode, Theme};
use crate::windows::media::{self, MediaWindow};

actions!(leview, [OpenFiles, FocusNext, FocusPrevious]);

/// Where a request to open files comes from.
pub enum Origin {
    /// Another process of Leview, which the user has just started.
    CommandLine,
    /// The Open dialog of a window, or files dropped on it.
    Window(WindowHandle<MediaWindow>),
}

/// Files that a later process of Leview brings, and who tells it whether they were opened.
pub struct Handed {
    paths: Vec<PathBuf>,
    /// From this moment on, the later process opens them itself.
    until: Instant,
    opened: Sender<bool>,
}

/// The program has no windows left and is ending.
struct Ending;

impl Global for Ending {}

/// Receives the files of later processes, from before there is anyone to open them.
pub fn listen(listener: Listener) -> UnboundedReceiver<Handed> {
    let (sender, handed) = unbounded();
    listener.listen(move |paths, until| {
        let (opened, wait) = mpsc::channel();
        // If nobody receives them, this process is ending and the other one opens them itself.
        let handed = Handed {
            paths,
            until,
            opened,
        };
        sender.unbounded_send(handed).is_ok() && wait.recv().unwrap_or(false)
    });
    handed
}

/// What was made ready before GPUI.
pub struct Start {
    pub files: Vec<Opening>,
    pub handed: Option<UnboundedReceiver<Handed>>,
    pub settings: Reading,
    pub pointer: Pointer,
}

/// Prepares the program and opens its first windows.
pub fn start(start: Start, cx: &mut App) {
    let Start {
        files,
        handed,
        settings,
        pointer,
    } = start;
    init(
        Language::for_windows(&leview_win::locale::display_languages()),
        cx,
    );
    settings.apply(cx);
    cx.set_global(pointer);
    cx.on_app_quit(|cx| {
        cx.global::<Preferences>().flush();
        async {}
    })
    .detach();
    if files.is_empty() {
        MediaWindow::open(None, false, cx);
    }
    for file in files {
        MediaWindow::open(Some(file), false, cx);
    }

    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.set_global(Ending);
        }
    })
    .detach();
    if let Some(handed) = handed {
        receive(handed, cx);
    }
}

/// Opens the files of later processes, unless it is too late for them.
fn receive(mut handed: UnboundedReceiver<Handed>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Ok(Handed {
            paths,
            until,
            opened,
        }) = handed.recv().await
        {
            let accepted = cx.update(|cx| {
                let accepted = !cx.has_global::<Ending>() && Instant::now() < until;
                if accepted {
                    open(paths, Origin::CommandLine, cx);
                }
                accepted
            });
            // The other process may have stopped waiting.
            let _ = opened.send(accepted);
        }
    })
    .detach();
}

/// Everything a window needs to exist first.
pub fn init(language: Language, cx: &mut App) {
    cx.set_global(Texts::new(language));
    cx.set_global(Theme::new(Mode::from(cx.window_appearance())));
    cx.set_global(Sources::default());
    cx.set_global(FolderSource::default());
    cx.set_global(Preferences::default());
    cx.set_global(Pointer(Rc::new(|| {})));
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFiles, None),
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
    cx.bind_keys(player::keys());
    cx.bind_keys(media::keys());
}

/// Opens files. Every way of opening one while Leview is running ends here.
///
/// Each file gets a new window, except that a start screen is used for the first one (BR-06).
pub fn open(paths: Vec<PathBuf>, origin: Origin, cx: &mut App) {
    // Deferred, because the window may be busy handling the event that brought us here.
    cx.defer(move |cx| {
        let is_start_screen = |window: &WindowHandle<MediaWindow>, cx: &App| {
            window.read(cx).is_ok_and(MediaWindow::is_start_screen)
        };
        let from_outside = matches!(origin, Origin::CommandLine);
        if from_outside && paths.is_empty() {
            MediaWindow::open(None, true, cx);
            return;
        }
        let start_screen = match origin {
            Origin::Window(window) => Some(window).filter(|window| is_start_screen(window, cx)),
            // The one in front, if there are several.
            Origin::CommandLine => cx
                .window_stack()
                .unwrap_or_else(|| cx.windows())
                .into_iter()
                .filter_map(|window| window.downcast())
                .find(|window| is_start_screen(window, cx)),
        };

        let mut paths = paths.into_iter();
        if let Some(window) = start_screen
            && let Some(path) = paths.next()
        {
            let shown = window.update(cx, |media, window, cx| {
                media.show(path.into(), window, cx);
                if from_outside {
                    bring_to_front(window);
                }
            });
            if let Err(error) = shown {
                trace::failure("open_failed", &error);
            }
        }
        for path in paths {
            MediaWindow::open(Some(path.into()), from_outside, cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;

    use super::*;
    use crate::opening::testing::use_fake_files;

    #[gpui::test]
    fn files_that_come_too_late_are_left_to_the_process_that_brought_them(cx: &mut TestAppContext) {
        let (sender, handed) = unbounded();
        cx.update(|cx| {
            init(Language::English, cx);
            use_fake_files(cx);
            receive(handed, cx);
        });
        let hand = |until: Instant, cx: &mut TestAppContext| {
            let (opened, answer) = mpsc::channel();
            let paths = vec![PathBuf::from(r"C:\1x1.png")];
            sender
                .unbounded_send(Handed {
                    paths,
                    until,
                    opened,
                })
                .unwrap();
            cx.run_until_parked();
            (answer.try_recv().unwrap(), cx.windows().len())
        };
        let minute = Duration::from_secs(60);
        assert_eq!(hand(Instant::now(), cx), (false, 0));
        assert_eq!(hand(Instant::now() + minute, cx), (true, 1));
        // The last window has closed, so this process is going away.
        cx.update(|cx| cx.set_global(Ending));
        assert_eq!(hand(Instant::now() + minute, cx), (false, 1));
    }
}
