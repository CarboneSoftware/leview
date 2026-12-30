//! A window with files that do not exist.

use gpui::{
    Modifiers, PinchEvent, TestAppContext, TouchPhase, VisualTestContext, WindowAppearance, point,
    px, size,
};
use leview_core::ErrorKind;
use leview_core::viewport::Drawing;

use super::*;
use crate::appearance::follow_windows;
use crate::i18n::Language;
use crate::opening::testing::{Fakes, use_fake_files};
use crate::ui::testing::{
    assert_announced, assert_read_with_the_keyboard, assert_tooltip, focused, press,
};
use crate::ui::tokens::{Mode, STRONG, Theme, space};
use crate::viewer::image::testing::{Shared, answer};
use crate::windows::MIN_SIZE;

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

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltip_of_the_start_screen_says_its_key(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    assert_tooltip(cx, "open", "Open…", "Ctrl+O");
}

#[gpui::test]
fn tab_goes_through_every_control_with_its_ring(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    assert!(cx.debug_bounds("focus-ring").is_none());
    for control in [
        "Settings", "Open…", "Minimize", "Maximize", "Close", "Settings",
    ] {
        press(cx, "tab");
        assert_eq!(focused(cx), control);
        assert!(cx.debug_bounds("focus-ring").is_some(), "{control}");
    }
    press(cx, "shift-tab");
    assert_eq!(focused(cx), "Close");
}

#[gpui::test]
fn the_chosen_file_is_shown_in_the_same_window(cx: &mut TestAppContext) {
    for keys in ["ctrl-o", "tab tab enter", "tab tab space"] {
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
fn the_first_dropped_file_uses_the_window_and_the_others_get_their_own(cx: &mut TestAppContext) {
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

/// GPUI takes nothing as being under the pointer after a key, and the files that are held do not change that.
fn press_a_key(cx: &mut VisualTestContext) {
    press(cx, "tab");
    assert!(cx.update(|window, _| window.last_input_was_keyboard()));
}

#[gpui::test]
fn files_can_be_dropped_after_a_key_in_every_view(cx: &mut TestAppContext) {
    for name in ["640x480.png", "film.mp4", "song.mp3", "first.xyz"] {
        let (media, cx) = open(Some(&format!(r"C:\{name}")), cx);
        let windows = cx.windows().len();
        press_a_key(cx);
        hold(&[r"C:\second.xyz", r"C:\third.xyz"], cx);
        cx.simulate_event(FileDropEvent::Submit { position: OVER });
        assert_eq!(cx.windows().len(), windows + 2, "{name}");
        assert!(media.read_with(cx, |media, _| media.held_files.is_none()));
        assert_eq!(title(cx), format!("{name} - Leview"));
    }
}

#[gpui::test]
fn files_can_be_dropped_on_the_controls_of_a_player(cx: &mut TestAppContext) {
    for name in ["film.mp4", "song.mp3"] {
        let (_, cx) = open(Some(&format!(r"C:\{name}")), cx);
        let windows = cx.windows().len();
        let position = cx.debug_bounds("play").unwrap().center();
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths([PathBuf::from(r"C:\second.xyz")].into_iter().collect()),
        });
        cx.simulate_event(FileDropEvent::Submit { position });
        assert_eq!(cx.windows().len(), windows + 1, "{name}");
    }
}

#[gpui::test]
fn the_start_screen_takes_files_after_a_key(cx: &mut TestAppContext) {
    let (media, cx) = open(None, cx);
    press_a_key(cx);
    hold(&[r"C:\a.xyz"], cx);
    assert_announced(cx, "Status", "Drop to open");
    // Those that leave are not opened by a later click.
    cx.simulate_event(FileDropEvent::Exited);
    assert_announced(cx, "Heading", "Drop a file here");
    cx.simulate_click(OVER, Modifiers::default());
    assert!(media.read_with(cx, |media, _| media.is_start_screen()));

    press_a_key(cx);
    hold(&[r"C:\b.xyz"], cx);
    cx.simulate_event(FileDropEvent::Submit { position: OVER });
    assert_announced(cx, "Label", "b.xyz");
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn files_can_be_dropped_again_after_escape_in_the_dialog(cx: &mut TestAppContext) {
    let (media, cx) = open(None, cx);
    let files: Vec<_> = (0..12)
        .map(|number| format!(r"C:\{number}\10x10.png"))
        .collect();
    let files: Vec<_> = files.iter().map(String::as_str).collect();
    let drop_all = |cx: &mut VisualTestContext| {
        hold(&files, cx);
        cx.simulate_event(FileDropEvent::Submit { position: OVER });
        cx.run_until_parked();
    };
    let is_held =
        |cx: &mut VisualTestContext| media.read_with(cx, |media, _| media.held_files.is_some());
    for _ in 0..2 {
        drop_all(cx);
        assert!(cx.debug_bounds("dialog").is_some());
        // Nothing behind the question answers, and nothing of it is left for later.
        press_a_key(cx);
        drop_all(cx);
        assert!(cx.debug_bounds("dialog").is_some() && !is_held(cx));
        press(cx, "escape");
        assert!(cx.debug_bounds("dialog").is_none() && !is_held(cx));
        assert_announced(cx, "Heading", "Drop a file here");
        assert_eq!(cx.windows().len(), 1);
    }
}

#[gpui::test]
fn the_question_of_many_windows_is_read_with_the_keyboard_when_it_does_not_fit(
    cx: &mut TestAppContext,
) {
    let (_, cx) = open(None, cx);
    cx.simulate_resize(size(px(420.0), px(200.0)));
    let files: Vec<_> = (0..12)
        .map(|number| format!(r"C:\{number}\10x10.png"))
        .collect();
    let files: Vec<_> = files.iter().map(String::as_str).collect();
    // A key, so that what follows is of the keyboard.
    press_a_key(cx);
    hold(&files, cx);
    cx.simulate_event(FileDropEvent::Submit { position: OVER });
    assert_read_with_the_keyboard(cx, "Open 12 windows?", &["Cancel", "Open 12 windows"]);
    press(cx, "escape");
    assert!(cx.debug_bounds("dialog").is_none());
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn two_fingers_zoom_after_a_key(cx: &mut TestAppContext) {
    let (media, cx) = open(Some(r"C:\640x480.png"), cx);
    let zoom = |cx: &mut VisualTestContext| {
        media.read_with(cx, |media, cx| media.image().unwrap().read(cx).zoom())
    };
    let before = zoom(cx);
    let pinch = |cx: &mut VisualTestContext| {
        cx.simulate_event(PinchEvent {
            position: OVER,
            delta: 0.5,
            modifiers: Modifiers::default(),
            phase: TouchPhase::Moved,
        });
        zoom(cx)
    };
    let once = pinch(cx);
    assert!(once > before);
    press_a_key(cx);
    assert!(pinch(cx) > once);
}

#[gpui::test]
fn an_image_is_shown_with_its_name(cx: &mut TestAppContext) {
    let (_, asked, cx) = open_with_images(Some(r"C:\Fotos\640x480.png"), cx);
    assert_announced(cx, "Image", "640x480.png");
    assert_eq!(title(cx), "640x480.png - Leview");
    // It was asked to fit what the window has between its bars.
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
    let whole = |out| Drawing::whole([4000, 3000], out);
    let first = whole(resize(800.0, cx));
    resize(700.0, cx);
    let last = whole(resize(600.0, cx));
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
        cx.update(|_, cx| app::open(paths, Origin::Outside, cx));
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
    assert_eq!(stage(1920, 1032, 1.0), [1280, 704]);
    assert_eq!(stage(3840, 2112, 1.5), [1920, 1056]);
    assert_eq!(stage(1366, 720, 1.25), [1366, 600]);
}

fn assert_inside_the_smallest_window(cx: &mut VisualTestContext, id: &'static str, margin: f32) {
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
fn the_more_menu_opens_files_and_the_settings(cx: &mut TestAppContext) {
    let (_, cx) = open(Some(r"C:\Studio session.prproj"), cx);
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        cx.run_until_parked();
        let centre = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(centre, Modifiers::default());
        cx.run_until_parked();
    };
    // With the pointer. Another press closes it and does nothing else.
    click(cx, "more");
    assert_announced(cx, "Menu", "More");
    assert_announced(cx, "MenuItem", "Open…");
    let bounds = cx.debug_bounds("menu").unwrap();
    let button = cx.debug_bounds("more").unwrap();
    assert_eq!(bounds.right(), button.right());
    cx.simulate_click(point(px(5.0), px(300.0)), Modifiers::default());
    assert!(cx.debug_bounds("menu").is_none());
    click(cx, "more");
    click(cx, "more-open");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu").is_none());

    // With the keyboard, which goes back to the button.
    press(cx, "tab tab enter");
    assert_eq!(focused(cx), "Open…");
    press(cx, "up");
    assert_eq!(focused(cx), "Settings");
    press(cx, "down end home");
    assert_eq!(focused(cx), "Open…");
    press(cx, "escape");
    assert_eq!(focused(cx), "More");
    assert!(cx.debug_bounds("menu").is_none());
    let windows = cx.windows().len();
    press(cx, "enter end enter");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows + 1);
}

#[gpui::test]
fn the_theme_follows_windows(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    for (appearance, mode) in [
        (WindowAppearance::Dark, Mode::Dark),
        (WindowAppearance::Light, Mode::Light),
    ] {
        cx.update(|_, cx| follow_windows(appearance, cx));
        assert_eq!(cx.update(|_, cx| Theme::of(cx)).mode, mode);
    }
}
