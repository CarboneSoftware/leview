//! The window of one file. Without a file it is the start screen.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, Context, DragMoveEvent, Entity, ExternalPaths, FileDropEvent,
    FocusHandle, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, Size, Styled, TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div,
    px, size,
};
use leview_core::{picture, trace};
use leview_win::window::Screen;

use super::start::{drop_screen, start_screen};
use crate::app::{self, FocusNext, FocusPrevious, OpenFiles, Origin};
use crate::ui::frame::{WindowFrame, bring_to_front};
use crate::ui::tokens::{Theme, size as sizes};
use crate::viewer::file_error::file_name;
use crate::viewer::image::{ImageView, Opening};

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
    File {
        name: SharedString,
        view: Entity<ImageView>,
    },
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

    pub fn is_start_screen(&self) -> bool {
        matches!(self.content, Content::Start)
    }

    /// Shows a file in this window, instead of what it had.
    pub fn show(&mut self, file: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let name = file_name(&file.path);
        window.set_window_title(&format!("{name} - {APP_NAME}"));
        // The control that had the focus may be gone.
        window.focus(&self.focus, cx);
        self.held_files = None;
        let view = cx.new(|cx| ImageView::new(file, window, cx));
        self.content = Content::File { name, view };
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
        let title = match &self.content {
            Content::Start => APP_NAME.into(),
            Content::File { name, .. } => name.clone(),
        };
        let stage = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(Theme::of(cx).colours.stage)
            .map(|stage| match (&self.content, self.held_files) {
                (Content::Start, Some(files)) => stage.child(drop_screen(files, cx)),
                (Content::Start, None) => stage.child(start_screen(cx)),
                (Content::File { view, .. }, _) => stage.child(view.clone()),
            });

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
            .child(WindowFrame::new(title, stage))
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
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowAppearance, point};
    use leview_core::ErrorKind;
    use serde_json::Value;

    use super::*;
    use crate::i18n::Language;
    use crate::ui::testing::press;
    use crate::ui::tokens::{Mode, STRONG, space};
    use crate::viewer::image::testing::{Asked, answer, use_fake_images};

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
    ) -> (
        Entity<MediaWindow>,
        Rc<RefCell<Asked>>,
        &'a mut VisualTestContext,
    ) {
        let asked = cx.update(|cx| {
            app::init(Language::English, cx);
            use_fake_images(cx)
        });
        let (media, cx) = cx.add_window_view(|window, cx| {
            let mut media = MediaWindow::new(window, cx);
            if let Some(path) = path {
                media.show(PathBuf::from(path).into(), window, cx);
            }
            media
        });
        cx.simulate_accessibility_activation();
        (media, asked, cx)
    }

    fn accessibility_tree(cx: &mut VisualTestContext) -> Value {
        cx.run_until_parked();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap();
        serde_json::from_str(&tree).unwrap()
    }

    /// Role and name of what a screen reader finds, in order.
    fn announced(cx: &mut VisualTestContext) -> Vec<(String, String)> {
        let tree = accessibility_tree(cx);
        let nodes = tree["nodes"].as_object().unwrap();
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let mut all: Vec<_> = nodes
            .values()
            .filter_map(|node| {
                let aria = &node["aria"];
                let name = text(&aria["label"]).or_else(|| text(&aria["value"]))?;
                Some((text(&aria["role"])?, name))
            })
            .collect();
        all.sort();
        all
    }

    fn assert_announced(cx: &mut VisualTestContext, role: &str, name: &str) {
        let announced = announced(cx);
        assert!(
            announced.iter().any(|(r, n)| r == role && n == name),
            "no {role} \"{name}\" in {announced:?}"
        );
    }

    fn focused(cx: &mut VisualTestContext) -> String {
        let tree = accessibility_tree(cx);
        let node = &tree["nodes"][tree["gpui_focus"].as_str().unwrap_or_default()];
        node["aria"]["label"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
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
        assert_eq!(asked.borrow().opened, [stage]);
        assert!(asked.borrow().rendered.is_empty(), "it was already right");
    }

    #[gpui::test]
    fn a_large_image_is_drawn_again_when_the_window_changes(cx: &mut TestAppContext) {
        let (_, asked, cx) = open_with_images(Some(r"C:\4000x3000.png"), cx);
        cx.run_until_parked();
        asked.borrow_mut().hold = true;
        let scale = cx.update(|window, _| window.scale_factor());
        let resize = |width: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(size(px(width), px(3000.0)));
            cx.run_until_parked();
            [width, width * 0.75].map(|side| (side * scale) as u32)
        };
        let first = resize(800.0, cx);
        resize(700.0, cx);
        let last = resize(600.0, cx);
        assert_eq!(asked.borrow().rendered, [first], "one at a time");
        answer(&asked, Ok);
        cx.run_until_parked();
        assert_eq!(
            asked.borrow().rendered,
            [first, last],
            "the ones between are left out"
        );

        // One that fails is not asked for again and again, and the image stays.
        answer(&asked, |_| Err(ErrorKind::Damaged));
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(asked.borrow().rendered.len(), 2);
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
