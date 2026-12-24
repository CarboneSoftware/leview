//! The view of a file that cannot be opened. Design: `file-error`.

use std::path::Path;

use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, px, text,
};

use leview_core::ErrorKind;

use crate::i18n::t;
use crate::ui::icon::{Icon, icon};
use crate::ui::tokens::{STRONG, StyledText, TITLE, Theme, space};

const FILE_ICON: f32 = 40.0;
const MAX_WIDTH: f32 = 480.0;

/// The name of a file as the user knows it.
pub fn file_name(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
        .into()
}

/// Says why `name` cannot be shown.
pub fn file_error(name: SharedString, reason: ErrorKind, cx: &App) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let (title, explanation) = texts(reason);
    let title = t(cx, title);
    div()
        .id("file-error")
        .role(Role::Alert)
        .accessibility_id("file-error")
        .debug_selector(|| "file-error".to_owned())
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .items_start()
        .gap(px(space::S16))
        // Without this, a long word would make it wider than the window.
        .min_w_0()
        .max_w(px(MAX_WIDTH))
        .p(px(space::S24))
        .child(icon(Icon::File, FILE_ICON, colours.text_2))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S8))
                .w_full()
                .child(
                    div()
                        .id("file-error-title")
                        .debug_selector(|| "file-error-title".to_owned())
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(title.clone())
                        .text(TITLE)
                        .child(title),
                )
                .child(
                    div()
                        .debug_selector(|| "file-error-name".to_owned())
                        .text(STRONG)
                        .child(text!(name)),
                )
                .child(
                    div()
                        .debug_selector(|| "file-error-text".to_owned())
                        .text_color(colours.text_2)
                        .child(text!(t(cx, explanation))),
                ),
        )
}

/// The title of a reason and what the user can do about it.
fn texts(reason: ErrorKind) -> (&'static str, &'static str) {
    match reason {
        ErrorKind::Unsupported => ("error-unsupported-title", "error-unsupported-text"),
        ErrorKind::Damaged => ("error-damaged-title", "error-damaged-text"),
        ErrorKind::NotFound => ("error-not-found-title", "error-not-found-text"),
        ErrorKind::NoPermission => ("error-no-permission-title", "error-no-permission-text"),
        ErrorKind::TooLarge => ("error-too-large-title", "error-too-large-text"),
        ErrorKind::DiskFull | ErrorKind::InUse | ErrorKind::Internal => {
            ("error-failed-title", "error-failed-text")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_last_part_of_the_path() {
        assert_eq!(
            file_name(Path::new(r"C:\Fotos\Año nuevo.prproj")),
            "Año nuevo.prproj"
        );
        assert_eq!(file_name(Path::new("notes.txt")), "notes.txt");
    }

    #[test]
    fn a_path_without_a_last_part_is_shown_whole() {
        assert_eq!(file_name(Path::new(r"C:\")), r"C:\");
    }
}
