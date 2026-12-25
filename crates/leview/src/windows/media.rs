//! The window of one file. Without a file it is the start screen.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Div, DragMoveEvent, Empty, Entity, ExternalPaths,
    FileDropEvent, FocusHandle, InteractiveElement, IntoElement, ParentElement, PathPromptOptions,
    Render, SharedString, Size, Styled, Task, TitlebarOptions, Window, WindowBounds, WindowOptions,
    canvas, div, px, size,
};
use leview_core::{Error, ErrorKind, picture, trace};
use leview_win::window::Screen;

use super::start::{drop_screen, start_screen};
use crate::app::{self, FocusNext, FocusPrevious, OpenFiles, Origin};
use crate::opening::{Opening, Source, Sources, received};
use crate::player::PlayerView;
use crate::ui::frame::{WindowFrame, bring_to_front, stage};
use crate::ui::tokens::{Theme, size as sizes};
use crate::viewer::file_error::{file_error, file_name};
use crate::viewer::image::{ImageView, LOADING_DELAY, loading, whole_stage};

const APP_NAME: &str = "Leview";

/// First sizes, reduced to fit the screen, and the smallest one. In design pixels.
const START_SIZE: Size<f32> = Size {
    width: 960.0,
    height: 640.0,
};
const MEDIA_SIZE: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};
const MIN_SIZE: Size<f32> = Size {
    width: 420.0,
    height: 480.0,
};

/// The real pixels that the first window will have for its image in this screen. It is known before the
/// window exists, so that the image can be ready at the same time as it.
pub fn first_stage(screen: Screen) -> picture::Size {
    let side = |design: f32, screen_side: i32, bar: f32| {
        let whole = (design * screen.scale).min(screen_side as f32);
        (whole - bar * screen.scale).round().max(1.0) as u32
    };
    [
        side(MEDIA_SIZE.width, screen.width, 0.0),
        side(MEDIA_SIZE.height, screen.height, sizes::TITLE_BAR),
    ]
}

enum Content {
    Start,
    File { name: SharedString, view: View },
}

/// What a window with a file shows.
enum View {
    /// It is not known yet what the file is. `late` once it has taken long enough to say so.
    Opening {
        late: bool,
        _tasks: [Task<()>; 2],
    },
    Image(Entity<ImageView>),
    /// It covers the whole window and has its own title bar.
    Player(Entity<PlayerView>),
    Failed(ErrorKind),
}

pub struct MediaWindow {
    focus: FocusHandle,
    content: Content,
    /// How many files the user is holding over the window.
    held_files: Option<usize>,
}

impl MediaWindow {
    /// Opens a new window with a file, or with the start screen. `from_outside` if the user is in another
    /// program, whose windows would cover it.
    pub fn open(file: Option<Opening>, from_outside: bool, cx: &mut App) {
        let first_size = if file.is_some() {
            MEDIA_SIZE
        } else {
            START_SIZE
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(first_size.width), px(first_size.height)),
                cx,
            ))),
            window_min_size: Some(size(px(MIN_SIZE.width), px(MIN_SIZE.height))),
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            // The first frame is on screen when the second one starts.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|_, _| trace::event("window_visible"));
            });
            if from_outside {
                bring_to_front(window);
            }
            cx.new(|cx| {
                let mut media = Self::new(window, cx);
                if let Some(file) = file {
                    media.show(file, window, cx);
                }
                media
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                trace::failure("window_failed", &error);
                cx.update(|cx| {
                    // Without a window nothing would ever close the program.
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            }
        })
        .detach();
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_appearance(window, |_, window, cx| {
            Theme::follow(window.appearance(), cx);
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            content: Content::Start,
            held_files: None,
        }
    }

    #[cfg(test)]
    pub fn player(&self) -> Option<&Entity<PlayerView>> {
        match &self.content {
            Content::File {
                view: View::Player(player),
                ..
            } => Some(player),
            _ => None,
        }
    }

    pub fn is_start_screen(&self) -> bool {
        matches!(self.content, Content::Start)
    }

    /// Shows a file in this window, instead of what it had.
    pub fn show(&mut self, file: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let Opening { path, early } = file;
        let name = file_name(&path);
        window.set_window_title(&format!("{name} - {APP_NAME}"));
        // The control that had the focus may be gone.
        window.focus(&self.focus, cx);
        self.held_files = None;
        let mut source = early.unwrap_or_else(|| {
            let sources = cx.global::<Sources>().0.clone();
            sources(path.clone(), whole_stage(window))
        });
        // One that started before the window is usually known by now.
        let known = source.try_recv().transpose();
        self.content = Content::File {
            name,
            view: View::Opening {
                late: false,
                _tasks: [Task::ready(()), Task::ready(())],
            },
        };
        if let Some(source) = known {
            self.opened(path, received(source), window, cx);
            return;
        }
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let source = received(source.await);
            let _ = this.update_in(cx, |this, window, cx| {
                this.opened(path, source, window, cx);
            });
        });
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOADING_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if let Content::File {
                    view: View::Opening { late, .. },
                    ..
                } = &mut this.content
                {
                    *late = true;
                    cx.notify();
                }
            });
        });
        if let Content::File {
            view: View::Opening { _tasks, .. },
            ..
        } = &mut self.content
        {
            *_tasks = [waiting, slow];
        }
        cx.notify();
    }

    /// Shows the file with what opens it.
    fn opened(
        &mut self,
        path: PathBuf,
        source: Result<Source, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::File { name, view } = &mut self.content else {
            return;
        };
        let late = matches!(view, View::Opening { late: true, .. });
        *view = match source {
            Ok(Source::Image(source, opened)) => {
                let name = name.clone();
                View::Image(cx.new(|cx| ImageView::new(name, source, opened, late, window, cx)))
            }
            Ok(Source::Video(worker, news)) => {
                View::Player(cx.new(|cx| PlayerView::new(path, worker, news, late, window, cx)))
            }
            Err(error) => {
                trace::failure("open_failed", &error);
                View::Failed(error.kind)
            }
        };
        cx.notify();
    }

    fn choose_files(&mut self, _: &OpenFiles, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = window.window_handle().downcast::<Self>() else {
            return;
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |_, cx| match chosen.await {
            Ok(Ok(Some(paths))) => cx.update(|cx| app::open(paths, Origin::Window(handle), cx)),
            Ok(Err(error)) => trace::failure("open_dialog_failed", &error),
            // Cancelled, or the window closed.
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn drop_files(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.hold_files(None, cx);
        if let Some(handle) = window.window_handle().downcast::<Self>() {
            app::open(files.paths().to_vec(), Origin::Window(handle), cx);
        }
    }

    fn hold_files(&mut self, files: Option<usize>, cx: &mut Context<Self>) {
        if self.held_files != files {
            self.held_files = files;
            cx.notify();
        }
    }
}

impl Render for MediaWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let in_frame = |title, view: AnyElement, cx: &App| {
            WindowFrame::new(title, stage(cx).child(view)).into_any_element()
        };
        let content = match &self.content {
            Content::Start => {
                let screen = match self.held_files {
                    Some(files) => drop_screen(files, cx).into_any_element(),
                    None => start_screen(cx).into_any_element(),
                };
                in_frame(APP_NAME.into(), screen, cx)
            }
            Content::File { name, view } => {
                let view = match view {
                    View::Player(player) => return self.whole(player.clone(), cx),
                    View::Image(image) => image.clone().into_any_element(),
                    View::Opening { late: true, .. } => loading(cx).into_any_element(),
                    View::Opening { late: false, .. } => Empty.into_any_element(),
                    View::Failed(reason) => {
                        file_error(name.clone(), *reason, cx).into_any_element()
                    }
                };
                in_frame(name.clone(), view, cx)
            }
        };
        self.whole(content, cx)
    }
}

impl MediaWindow {
    /// What every window answers to, around what it shows.
    fn whole(&self, content: impl IntoElement, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::choose_files))
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let files = event.drag(cx).paths().len();
                    this.hold_files(Some(files), cx);
                }),
            )
            .on_drop(cx.listener(Self::drop_files))
            .child(content)
            .child(files_left(cx))
    }
}

/// Listens for held files that leave the window without being dropped. GPUI has no event of an element
/// for it.
fn files_left(cx: &mut Context<MediaWindow>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &FileDropEvent, _, _, cx| {
                if matches!(event, FileDropEvent::Exited) {
                    let _ = this.update(cx, |this, cx| this.hold_files(None, cx));
                }
            });
        },
    )
    .absolute()
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowAppearance, point};
    use leview_core::ErrorKind;

    use super::*;
    use crate::i18n::Language;
    use crate::opening::testing::{Fakes, use_fake_files};
    use crate::ui::testing::{assert_announced, focused, press};
    use crate::ui::tokens::{Mode, STRONG, space};
    use crate::viewer::image::testing::{Shared, answer};

    fn open<'a>(
        path: Option<&str>,
        cx: &'a mut TestAppContext,
    ) -> (Entity<MediaWindow>, &'a mut VisualTestContext) {
        let (media, _, cx) = open_with_images(path, cx);
        (media, cx)
    }

    /// Also returns what the window asks of its images.
    fn open_with_images<'a>(
        path: Option<&str>,
        cx: &'a mut TestAppContext,
    ) -> (Entity<MediaWindow>, Shared, &'a mut VisualTestContext) {
        let Fakes { images, .. } = cx.update(|cx| {
            app::init(Language::English, cx);
            use_fake_files(cx)
        });
        let (media, cx) = cx.add_window_view(|window, cx| {
            let mut media = MediaWindow::new(window, cx);
            if let Some(path) = path {
                media.show(PathBuf::from(path).into(), window, cx);
            }
            media
        });
        cx.simulate_accessibility_activation();
        (media, images, cx)
    }

    fn title(cx: &mut VisualTestContext) -> String {
        cx.window_title().unwrap_or_default()
    }

    #[gpui::test]
    fn the_start_screen_offers_to_open_a_file(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        assert_announced(cx, "Label", "Leview");
        assert_announced(cx, "Heading", "Drop a file here");
        assert_announced(cx, "Label", "An image, a video or a song");
        assert_announced(cx, "Button", "Open…");
        for control in ["Minimize", "Maximize", "Close"] {
            assert_announced(cx, "Button", control);
        }
    }

    #[gpui::test]
    fn tab_goes_through_every_control_with_its_ring(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        assert!(cx.debug_bounds("focus-ring").is_none());
        for control in ["Open…", "Minimize", "Maximize", "Close", "Open…"] {
            press(cx, "tab");
            assert_eq!(focused(cx), control);
            assert!(cx.debug_bounds("focus-ring").is_some(), "{control}");
        }
        press(cx, "shift-tab");
        assert_eq!(focused(cx), "Close");
    }

    #[gpui::test]
    fn the_chosen_file_is_shown_in_the_same_window(cx: &mut TestAppContext) {
        for keys in ["ctrl-o", "tab enter", "tab space"] {
            let (media, cx) = open(None, cx);
            let windows = cx.windows().len();
            press(cx, keys);
            assert!(cx.did_prompt_for_paths(), "{keys}");
            cx.simulate_path_prompt_response(|options| {
                assert!(options.files && options.multiple && !options.directories);
                Some(vec![r"C:\Work\Studio session.prproj".into()])
            });
            cx.run_until_parked();

            assert!(!media.read_with(cx, |media, _| media.is_start_screen()));
            assert_announced(cx, "Alert", "Leview can’t open this format");
            assert_announced(cx, "Label", "Studio session.prproj");
            assert_eq!(title(cx), "Studio session.prproj - Leview");
            assert_eq!(cx.windows().len(), windows);
        }
    }

    #[gpui::test]
    fn the_open_button_answers_to_the_pointer(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        let centre = cx.debug_bounds("open").unwrap().center();
        cx.simulate_click(centre, Modifiers::default());
        assert!(cx.did_prompt_for_paths());
    }

    #[gpui::test]
    fn cancelling_the_dialog_changes_nothing(cx: &mut TestAppContext) {
        let (media, cx) = open(None, cx);
        press(cx, "ctrl-o");
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert!(media.read_with(cx, |media, _| media.is_start_screen()));
        assert_eq!(cx.windows().len(), 1);
    }

    const OVER: gpui::Point<gpui::Pixels> = point(px(300.0), px(300.0));

    fn hold(files: &[&str], cx: &mut VisualTestContext) {
        cx.simulate_event(FileDropEvent::Entered {
            position: OVER,
            paths: ExternalPaths(files.iter().map(PathBuf::from).collect()),
        });
    }

    #[gpui::test]
    fn held_files_are_counted_until_they_leave(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        hold(&["a.jpg", "b.jpg", "c.jpg"], cx);
        assert_announced(cx, "Status", "Drop to open");
        assert_announced(cx, "Label", "3 files");

        cx.simulate_event(FileDropEvent::Exited);
        assert_announced(cx, "Heading", "Drop a file here");
    }

    #[gpui::test]
    fn the_first_dropped_file_uses_the_window_and_the_others_get_their_own(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open(None, cx);
        hold(&[r"C:\a.xyz", r"C:\b.xyz"], cx);
        cx.simulate_event(FileDropEvent::Submit { position: OVER });
        assert_announced(cx, "Label", "a.xyz");
        assert_eq!(cx.windows().len(), 2);
    }

    #[gpui::test]
    fn a_window_with_a_file_keeps_it_when_another_is_opened(cx: &mut TestAppContext) {
        let (_, cx) = open(Some(r"C:\first.xyz"), cx);
        hold(&[r"C:\second.xyz"], cx);
        cx.simulate_event(FileDropEvent::Submit { position: OVER });
        assert_announced(cx, "Label", "first.xyz");
        assert_eq!(cx.windows().len(), 2);
    }

    #[gpui::test]
    fn an_image_is_shown_with_its_name(cx: &mut TestAppContext) {
        let (_, asked, cx) = open_with_images(Some(r"C:\Fotos\640x480.png"), cx);
        assert_announced(cx, "Image", "640x480.png");
        assert_eq!(title(cx), "640x480.png - Leview");
        // It was asked to fit what the window has below its title bar.
        let stage = cx.debug_bounds("image").unwrap().size;
        let scale = cx.update(|window, _| window.scale_factor());
        let stage = [stage.width, stage.height].map(|side| (f32::from(side) * scale) as u32);
        assert_eq!(asked.lock().unwrap().opened, [stage]);
        assert!(
            asked.lock().unwrap().rendered.is_empty(),
            "it was already right"
        );
    }

    #[gpui::test]
    fn a_large_image_is_drawn_again_when_the_window_changes(cx: &mut TestAppContext) {
        let (_, asked, cx) = open_with_images(Some(r"C:\4000x3000.png"), cx);
        cx.run_until_parked();
        asked.lock().unwrap().hold = true;
        let scale = cx.update(|window, _| window.scale_factor());
        let resize = |width: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(size(px(width), px(3000.0)));
            cx.run_until_parked();
            [width, width * 0.75].map(|side| (side * scale) as u32)
        };
        let first = resize(800.0, cx);
        resize(700.0, cx);
        let last = resize(600.0, cx);
        assert_eq!(asked.lock().unwrap().rendered, [first], "one at a time");
        answer(&asked, Ok);
        cx.run_until_parked();
        assert_eq!(
            asked.lock().unwrap().rendered,
            [first, last],
            "the ones between are left out"
        );

        // One that fails is not asked for again and again, and the image stays.
        answer(&asked, |_| Err(ErrorKind::Damaged));
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(asked.lock().unwrap().rendered.len(), 2);
        assert_announced(cx, "Image", "4000x3000.png");
    }

    #[gpui::test]
    fn a_slow_image_says_that_it_is_opening(cx: &mut TestAppContext) {
        let (_, cx) = open(Some(r"C:\slow.png"), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("loading").is_none(), "it would blink");
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(250));
        assert_announced(cx, "Status", "Opening…");
    }

    #[gpui::test]
    fn an_error_says_the_name_and_the_reason(cx: &mut TestAppContext) {
        for (file, title) in [
            ("notes.txt", "Leview can’t open this format"),
            ("damaged.png", "This file is damaged"),
            ("not_found.png", "This file is no longer here"),
            (
                "no_permission.png",
                "You don’t have permission to open this file",
            ),
            ("too_large.png", "This file is too large for Leview"),
            ("in_use.png", "Leview couldn’t open this file"),
            ("internal.png", "Leview couldn’t open this file"),
            ("nobody.png", "Leview couldn’t open this file"),
        ] {
            let (_, cx) = open(Some(&format!(r"C:\{file}")), cx);
            assert_announced(cx, "Alert", title);
            assert_announced(cx, "Label", file);
        }
    }

    #[gpui::test]
    fn a_file_of_the_command_line_uses_a_start_screen(cx: &mut TestAppContext) {
        let (media, cx) = open(None, cx);
        let ask = |paths: &[&str], cx: &mut VisualTestContext| {
            let paths = paths.iter().map(PathBuf::from).collect();
            cx.update(|_, cx| app::open(paths, Origin::CommandLine, cx));
            cx.run_until_parked();
            cx.windows().len()
        };
        assert_eq!(ask(&[r"C:\1x1.png"], cx), 1);
        assert!(!media.read_with(cx, |media, _| media.is_start_screen()));
        assert_announced(cx, "Image", "1x1.png");
        // From here on, there is no start screen to use.
        assert_eq!(ask(&[r"C:\2x2.png", r"C:\3x3.png"], cx), 3);
        assert_announced(cx, "Image", "1x1.png");
        assert_eq!(ask(&[], cx), 4);
    }

    #[test]
    fn the_first_stage_fits_in_the_screen() {
        let stage = |width, height, scale| {
            first_stage(Screen {
                width,
                height,
                scale,
            })
        };
        assert_eq!(stage(1920, 1032, 1.0), [1280, 756]);
        assert_eq!(stage(3840, 2112, 1.5), [1920, 1134]);
        assert_eq!(stage(1366, 720, 1.25), [1366, 665]);
    }

    fn assert_inside_the_smallest_window(
        cx: &mut VisualTestContext,
        id: &'static str,
        margin: f32,
    ) {
        let bounds = cx.debug_bounds(id).unwrap();
        let margin = px(margin);
        assert!(
            bounds.left() >= margin
                && bounds.top() >= margin
                && bounds.right() <= px(MIN_SIZE.width) - margin
                && bounds.bottom() <= px(MIN_SIZE.height) - margin,
            "{id} is at {bounds:?}"
        );
    }

    fn shrink(cx: &mut VisualTestContext) {
        cx.simulate_resize(size(px(MIN_SIZE.width), px(MIN_SIZE.height)));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn everything_fits_in_the_smallest_window(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        shrink(cx);
        for control in ["open", "window-minimise", "window-close"] {
            assert_inside_the_smallest_window(cx, control, 0.0);
        }
    }

    #[gpui::test]
    fn a_long_name_fits_in_the_smallest_window(cx: &mut TestAppContext) {
        let word = "sesion".repeat(14);
        for name in [word.clone(), word.replace("nses", "n ses")] {
            let (_, cx) = open(Some(&format!(r"C:\{name}.prproj")), cx);
            shrink(cx);
            for control in ["file-error", "window-minimise", "window-close"] {
                assert_inside_the_smallest_window(cx, control, 0.0);
            }
            for text in ["file-error-title", "file-error-name", "file-error-text"] {
                assert_inside_the_smallest_window(cx, text, space::S24);
            }
            let name_height = cx.debug_bounds("file-error-name").unwrap().size.height;
            assert!(name_height > px(STRONG.line), "the name is not wrapped");
        }
    }

    #[gpui::test]
    fn the_theme_follows_windows(cx: &mut TestAppContext) {
        let (_, cx) = open(None, cx);
        for (appearance, mode) in [
            (WindowAppearance::Dark, Mode::Dark),
            (WindowAppearance::Light, Mode::Light),
        ] {
            cx.update(|_, cx| Theme::follow(appearance, cx));
            assert_eq!(cx.update(|_, cx| Theme::of(cx)), Theme::new(mode));
        }
    }
}
