//! The More menu of every view, with what is not in its bars. Design: `*-more`.

use gpui::{App, Entity, FocusHandle, IntoElement, ParentElement, Styled, Window, div, px};

use super::settings;
use crate::app::OpenFiles;
use crate::ui::button::IconButton;
use crate::ui::icon::Icon;
use crate::ui::menu::{Entry, Item, MenuButton};
use crate::ui::tokens::space;

const ENTRIES: [Entry; 3] = [
    Entry::Item(Item {
        id: "more-open",
        icon: Icon::Open,
        label: "menu-open",
        shortcut: Some("shortcut-open"),
        act: |window, cx| window.dispatch_action(Box::new(OpenFiles), cx),
    }),
    Entry::Separator,
    Entry::Item(Item {
        id: "more-settings",
        icon: Icon::Settings,
        label: "menu-settings",
        shortcut: None,
        act: |_, cx| settings::open(cx),
    }),
];

/// `view` is the focus of the view where it is.
pub fn more_menu(view: &FocusHandle, window: &mut Window, cx: &mut App) -> Entity<MenuButton> {
    MenuButton::new("more", Icon::More, "menu-more", &ENTRIES, view, window, cx)
}

/// What every view has at the end of its title bar.
pub fn actions(info: IconButton, more: &Entity<MenuButton>) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::S4))
        .child(info)
        .child(more.clone())
}
