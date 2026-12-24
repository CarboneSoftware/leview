//! What happens in the whole program: its start and the requests to open files.

use std::path::PathBuf;

use gpui::{App, KeyBinding, WindowHandle, actions};
use leview_core::trace;

use crate::i18n::{Language, Texts};
use crate::ui::tokens::{Mode, Theme};
use crate::windows::media::MediaWindow;

actions!(leview, [OpenFiles, FocusNext, FocusPrevious]);

/// Where a request to open files comes from.
pub enum Origin {
    CommandLine,
    /// The Open dialog of a window, or files dropped on it.
    Window(WindowHandle<MediaWindow>),
}

/// Prepares the program and opens its first windows.
pub fn start(paths: Vec<PathBuf>, cx: &mut App) {
    init(
        Language::for_windows(&leview_win::locale::display_languages()),
        cx,
    );
    if paths.is_empty() {
        MediaWindow::open(None, cx);
    } else {
        open(paths, Origin::CommandLine, cx);
    }
}

/// Everything a window needs to exist first.
pub fn init(language: Language, cx: &mut App) {
    cx.set_global(Texts::new(language));
    cx.set_global(Theme::new(Mode::from(cx.window_appearance())));
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFiles, None),
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
}

/// Opens files. Every way of opening one ends here.
///
/// Each file gets a new window, except that a start screen is used for the first one (BR-06).
pub fn open(paths: Vec<PathBuf>, origin: Origin, cx: &mut App) {
    match origin {
        Origin::CommandLine => open_windows(paths, cx),
        // Deferred, because that window is busy handling the event that brought us here.
        Origin::Window(window) => cx.defer(move |cx| {
            let mut paths = paths.into_iter();
            if window.read(cx).is_ok_and(MediaWindow::is_start_screen)
                && let Some(path) = paths.next()
                && let Err(error) =
                    window.update(cx, |media, window, cx| media.show(path, window, cx))
            {
                trace::failure("open_failed", &error);
            }
            open_windows(paths, cx);
        }),
    }
}

fn open_windows(paths: impl IntoIterator<Item = PathBuf>, cx: &mut App) {
    for path in paths {
        MediaWindow::open(Some(path), cx);
    }
}
