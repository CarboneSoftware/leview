//! What happens in the whole program: its start and the requests to open files.

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    App, AppContext, Context, FutureExt, Global, KeyBinding, Window, WindowHandle, actions,
};
use leview_core::formats::{Family, family_of_name};
use leview_core::open_plan::OpenPlan;
use leview_core::settings::Preset;
use leview_core::trace;
use leview_win::instance::Listener;

use crate::appearance::{Accents, System};
use crate::i18n::{Language, Texts};
use crate::opening::{FolderSource, MusicTools, Opening, Sources};
use crate::player::{self, Pointer};
use crate::preferences::{Preferences, Reading};
use crate::ui::frame::bring_to_front;
use crate::ui::tokens::{Mode, Theme, preset};
use crate::ui::{dialog, menu};
use crate::windows::media::{self, MediaWindow};
use crate::workers::recognise;

actions!(leview, [OpenFiles, FocusNext, FocusPrevious]);

/// How long to look at files whose names say nothing, before there is any window for them.
const LOOK: Duration = Duration::from_secs(1);

/// Where a request to open files comes from.
#[derive(Clone, Copy)]
pub enum Origin {
    /// The start of the program.
    Start,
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
    pub accents: Accents,
    pub pointer: Pointer,
}

/// Prepares the program and opens its first windows.
pub fn start(start: Start, cx: &mut App) {
    let Start {
        files,
        handed,
        settings,
        accents,
        pointer,
    } = start;
    init(
        Language::for_windows(&leview_win::locale::display_languages()),
        cx,
    );
    settings.apply(cx);
    accents.follow(cx);
    cx.set_global(pointer);
    cx.on_app_quit(|cx| {
        cx.global::<Preferences>().flush();
        async {}
    })
    .detach();
    open_files(files, Origin::Start, cx);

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
    let mode = Mode::from(cx.window_appearance());
    cx.set_global(System {
        mode,
        language,
        accent: None,
    });
    cx.set_global(Texts::new(language));
    cx.set_global(Theme::new(mode, preset(Preset::default())));
    cx.set_global(Sources::default());
    cx.set_global(FolderSource::default());
    cx.set_global(MusicTools::default());
    cx.set_global(Preferences::default());
    cx.set_global(Pointer::new(|| {}));
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFiles, None),
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
    cx.bind_keys(player::keys());
    cx.bind_keys(media::keys());
    cx.bind_keys(dialog::keys());
    cx.bind_keys(menu::keys());
}

/// Opens files. Every way of opening one while Leview is running ends here.
///
/// Each image and each video gets a new window, and the songs share one (FR-02). A start screen is used for the first
/// one (BR-06).
pub fn open(paths: Vec<PathBuf>, origin: Origin, cx: &mut App) {
    let files = paths.into_iter().map(Opening::from).collect();
    // Deferred, because the window may be busy handling the event that brought us here.
    cx.defer(move |cx| open_files(files, origin, cx));
}

fn open_files(files: Vec<Opening>, origin: Origin, cx: &mut App) {
    let families: Vec<_> = files
        .iter()
        .map(|file| family_of_name(&file.path))
        .collect();
    // A window opens one file whatever it is.
    if files.len() <= 1 || families.iter().all(Option::is_some) {
        return follow_plan(OpenPlan::new(families.into_iter().zip(files)), origin, cx);
    }
    let paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
    let known = families.clone();
    let looking = cx.background_spawn(async move {
        let look = |(family, path): (Option<Family>, PathBuf)| {
            // What it is not said here, its window says.
            family.or_else(|| recognise(&path).ok().map(|format| format.family))
        };
        known.into_iter().zip(paths).map(look).collect()
    });
    cx.spawn(async move |cx| {
        let looking = looking.with_timeout(LOOK, cx.background_executor());
        let families = looking.await.unwrap_or(families);
        cx.update(|cx| follow_plan(OpenPlan::new(families.into_iter().zip(files)), origin, cx));
    })
    .detach();
}

/// Asks the user first if there are many windows. Without files, it is a new start screen.
fn follow_plan(plan: OpenPlan<Opening>, origin: Origin, cx: &mut App) {
    if !plan.needs_confirmation() {
        return open_plan(plan, origin, cx);
    }
    let ask = move |media: &mut MediaWindow, window: &mut Window, cx: &mut Context<MediaWindow>| {
        media.ask_to_open(plan, window, cx);
        if matches!(origin, Origin::CommandLine) {
            bring_to_front(window);
        }
    };
    let window = match origin {
        Origin::Window(window) => Some(window),
        Origin::Start | Origin::CommandLine => start_screen(origin, cx),
    };
    match window {
        Some(window) => {
            // If it has closed, nobody is waiting for these files.
            if let Err(error) = window.update(cx, ask) {
                trace::failure("open_failed", &error);
            }
        }
        None => MediaWindow::open_with(media::START_SIZE, ask, cx),
    }
}

/// Opens the windows of a plan.
pub fn open_plan(plan: OpenPlan<Opening>, origin: Origin, cx: &mut App) {
    let from_outside = matches!(origin, Origin::CommandLine);
    let OpenPlan { mut media, songs } = plan;
    media.extend(as_queue(songs));
    if media.is_empty() {
        if !matches!(origin, Origin::Window(_)) {
            MediaWindow::open(None, from_outside, cx);
        }
        return;
    }
    let mut files = media.into_iter();
    if let Some(window) = start_screen(origin, cx)
        && let Some(file) = files.next()
    {
        let shown = window.update(cx, |media, window, cx| {
            media.show(file, window, cx);
            if from_outside {
                bring_to_front(window);
            }
        });
        if let Err(error) = shown {
            trace::failure("open_failed", &error);
        }
    }
    for file in files {
        MediaWindow::open(Some(file), from_outside, cx);
    }
}

/// What the window of these songs has to show. One alone plays with those of its folder.
fn as_queue(songs: Vec<Opening>) -> Option<Opening> {
    let paths: Vec<_> = songs.iter().map(|song| song.path.clone()).collect();
    let first = songs.into_iter().next()?;
    Some(Opening {
        songs: if paths.len() > 1 { paths } else { Vec::new() },
        ..first
    })
}

/// The start screen that a request can use.
fn start_screen(origin: Origin, cx: &App) -> Option<WindowHandle<MediaWindow>> {
    let is_start_screen = |window: &WindowHandle<MediaWindow>| {
        window.read(cx).is_ok_and(MediaWindow::is_start_screen)
    };
    match origin {
        Origin::Start => None,
        Origin::Window(window) => Some(window).filter(is_start_screen),
        // The one in front, if there are several.
        Origin::CommandLine => cx
            .window_stack()
            .unwrap_or_else(|| cx.windows())
            .into_iter()
            .filter_map(|window| window.downcast())
            .find(is_start_screen),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{TestAppContext, VisualTestContext, px, size};

    use super::*;
    use crate::opening::testing::{Fakes, use_fake_files};
    use crate::ui::testing::{announced, assert_announced, focused, press};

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

    fn prepare(cx: &mut TestAppContext) -> Fakes {
        cx.update(|cx| {
            init(Language::English, cx);
            use_fake_files(cx)
        })
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        let folder = PathBuf::from(r"C:\Files");
        names.iter().map(|name| folder.join(name)).collect()
    }

    fn many(count: usize) -> Vec<String> {
        (1..=count)
            .map(|number| format!("{number}x9.png"))
            .collect()
    }

    /// Opens these files at the start of the program.
    fn start_with(names: &[&str], cx: &mut TestAppContext) {
        let files = paths(names).into_iter().map(Opening::from).collect();
        cx.update(|cx| open_files(files, Origin::Start, cx));
        cx.run_until_parked();
    }

    /// The titles of all the windows, without the name of the program.
    fn titles(cx: &mut TestAppContext) -> Vec<String> {
        cx.run_until_parked();
        let mut titles: Vec<_> = cx
            .windows()
            .into_iter()
            .map(|window| {
                let title = VisualTestContext::from_window(window, cx)
                    .window_title()
                    .unwrap_or_default();
                title.trim_end_matches(" - Leview").to_owned()
            })
            .collect();
        titles.sort();
        titles
    }

    fn only_window(cx: &mut TestAppContext) -> VisualTestContext {
        let windows = cx.windows();
        assert_eq!(windows.len(), 1);
        let mut cx = VisualTestContext::from_window(windows[0], cx);
        cx.simulate_accessibility_activation();
        cx.simulate_resize(size(px(1000.0), px(696.0)));
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn images_and_videos_get_a_window_each_and_songs_share_one(cx: &mut TestAppContext) {
        let fakes = prepare(cx);
        start_with(
            &["10x10.png", "1.mp3", "2.mp3", "trip.mp4", "3.mp3", "4.mp3"],
            cx,
        );
        assert_eq!(titles(cx), ["1.mp3", "10x10.png", "trip.mp4"]);
        assert_eq!(fakes.players.borrow().len(), 2, "a player for each window");
        assert_eq!(
            fakes.folder.lock().unwrap().reads,
            2,
            "those of the image and of the video"
        );
    }

    #[gpui::test]
    fn ten_songs_open_one_window_and_three_images_open_three(cx: &mut TestAppContext) {
        prepare(cx);
        let songs: Vec<_> = (1..=10).map(|number| format!("{number}.mp3")).collect();
        start_with(&songs.iter().map(String::as_str).collect::<Vec<_>>(), cx);
        assert_eq!(titles(cx), ["1.mp3"]);
        cx.update(|cx| {
            open(
                paths(&["10x10.png", "20x20.png", "30x30.png"]),
                Origin::CommandLine,
                cx,
            )
        });
        assert_eq!(titles(cx), ["1.mp3", "10x10.png", "20x20.png", "30x30.png"]);
    }

    #[gpui::test]
    fn the_first_size_depends_on_what_the_window_is_for(cx: &mut TestAppContext) {
        prepare(cx);
        for (names, width) in [
            (&[][..], 960.0),
            (&["1.mp3"], 960.0),
            (&["1.mp3", "2.mp3"], 960.0),
            (&["10x10.png"], 1280.0),
            (&["trip.mp4"], 1280.0),
        ] {
            start_with(names, cx);
            let window = *cx.windows().last().unwrap();
            let found = cx.update(|cx| {
                let size = window.update(cx, |_, window, _| window.viewport_size());
                size.unwrap().width
            });
            assert_eq!(found, px(width), "{names:?}");
        }
    }

    #[gpui::test]
    fn the_start_screen_is_used_for_one_of_the_files(cx: &mut TestAppContext) {
        prepare(cx);
        start_with(&[], cx);
        let start = cx.windows()[0].downcast::<MediaWindow>().unwrap();
        cx.update(|cx| {
            let files = paths(&["1.mp3", "10x10.png", "2.mp3"]);
            open(files, Origin::Window(start), cx);
        });
        assert_eq!(titles(cx), ["1.mp3", "10x10.png"]);
        // It has a file now, so the next ones get their own.
        cx.update(|cx| open(paths(&["20x20.png"]), Origin::Window(start), cx));
        assert_eq!(titles(cx), ["1.mp3", "10x10.png", "20x20.png"]);
    }

    #[gpui::test]
    fn many_windows_are_asked_for_first(cx: &mut TestAppContext) {
        prepare(cx);
        let mut names = many(14);
        let names: Vec<_> = names.iter_mut().map(|name| name.as_str()).collect();
        start_with(&names, cx);
        let mut window = only_window(cx);
        assert_announced(&mut window, "Dialog", "Open 14 windows?");
        let text = "You chose 14 images and videos, and each one opens in its own window.";
        assert_announced(&mut window, "Label", text);
        // Tab stays in the dialog, in both directions.
        for keys in ["tab", "shift-tab"] {
            let mut reached = Vec::new();
            for _ in 0..4 {
                press(&mut window, keys);
                reached.push(focused(&mut window));
            }
            reached.sort();
            reached.dedup();
            assert_eq!(reached, ["Cancel", "Open 14 windows"], "{keys}");
        }
        // Nothing else opens meanwhile.
        press(&mut window, "ctrl-o");
        assert!(!window.did_prompt_for_paths());

        press(&mut window, "escape");
        assert_eq!(cx.windows().len(), 1);
        let mut window = only_window(cx);
        assert_announced(&mut window, "Heading", "Drop a file here");
        assert!(
            !announced(&mut window)
                .iter()
                .any(|(role, _)| role == "Dialog")
        );

        cx.update(|cx| open(paths(&names), Origin::CommandLine, cx));
        cx.run_until_parked();
        press(&mut only_window(cx), "enter");
        assert_eq!(titles(cx).len(), 14, "the start screen has one of them");
        assert!(!titles(cx).contains(&"Leview".to_owned()));
    }

    #[gpui::test]
    fn the_question_counts_the_window_of_the_songs(cx: &mut TestAppContext) {
        prepare(cx);
        let mut names = many(11);
        names.extend(["1.mp3".to_owned(), "2.mp3".to_owned()]);
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        start_with(&names, cx);
        let mut window = only_window(cx);
        assert_announced(&mut window, "Dialog", "Open 12 windows?");
        assert_announced(
            &mut window,
            "Label",
            "You chose 11 images and videos, and each one opens in its own window. \
             The 2 songs open together in one more window.",
        );
        press(&mut window, "tab tab space");
        assert_eq!(titles(cx).len(), 12);
        // Ten are not too many.
        let files = paths(&names[..10]);
        cx.update(|cx| open(files, Origin::CommandLine, cx));
        assert_eq!(titles(cx).len(), 22);
    }

    #[gpui::test]
    fn a_window_with_a_file_asks_and_stays_as_it_was(cx: &mut TestAppContext) {
        prepare(cx);
        start_with(&["1.mp3"], cx);
        let handle = cx.windows()[0].downcast::<MediaWindow>().unwrap();
        let mut window = only_window(cx);
        let names = many(11);
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        window.update(|_, cx| open(paths(&names), Origin::Window(handle), cx));
        assert_announced(&mut window, "Dialog", "Open 11 windows?");
        let button = window.debug_bounds("dialog-accept").unwrap().center();
        window.simulate_click(button, gpui::Modifiers::default());
        assert_eq!(titles(cx).len(), 12);
        assert!(titles(cx).contains(&"1.mp3".to_owned()));
    }

    #[gpui::test]
    fn files_whose_names_say_nothing_are_looked_at(cx: &mut TestAppContext) {
        prepare(cx);
        let folder = std::env::temp_dir().join(format!("leview-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let song = folder.join("a song");
        std::fs::write(&song, b"fLaC\0\0\0\x22").unwrap();
        let files = vec![PathBuf::from(r"C:\Files\1.mp3"), song];
        cx.update(|cx| open(files, Origin::CommandLine, cx));
        assert_eq!(titles(cx), ["1.mp3"], "both are songs");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
