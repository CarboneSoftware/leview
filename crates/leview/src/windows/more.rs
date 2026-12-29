//! What every view has at the end of its title bar: what is done with its file, and the More menu with what is not in
//! the bars. Design: `*-more` and `*-narrow`.

use gpui::prelude::FluentBuilder;
use gpui::{
    Action, App, ClickEvent, Entity, FocusHandle, IntoElement, ParentElement, SharedString, Styled,
    Window, div, px,
};

use super::media::{
    CopyFile, DeleteFile, EditFile, PrintFile, SaveAs, SaveFrame, SaveFrameAs, ShowInFolder,
};
use super::settings;
use crate::app::OpenFiles;
use crate::i18n::t;
use crate::player::bar::is_narrow;
use crate::player::tracks::ChooseSpeed;
use crate::ui::button::IconButton;
use crate::ui::icon::Icon;
use crate::ui::menu::{Entry, Item, MenuButton};
use crate::ui::tokens::{Theme, space};

const SAVE: &str = "more-save-as";
const FRAME: &str = "more-save-frame";
const FRAME_AS: &str = "more-save-frame-as";
const COPY: &str = "more-copy";
const DELETE: &str = "more-delete";
const SHOW: &str = "more-show";
const PRINT: &str = "more-print";
const SPEED: &str = "more-speed";
const SEPARATOR_HEIGHT: f32 = 20.0;

const ENTRIES: [Entry; 13] = [
    Entry::Item(Item {
        id: SAVE,
        icon: Icon::SaveAs,
        label: "file-save-as",
        shortcut: Some("shortcut-save"),
        act: |window, cx| window.dispatch_action(Box::new(SaveAs), cx),
    }),
    Entry::Item(Item {
        id: FRAME,
        icon: Icon::Frame,
        label: "frame-save",
        shortcut: Some("shortcut-save-frame"),
        act: |window, cx| window.dispatch_action(Box::new(SaveFrame), cx),
    }),
    Entry::Item(Item {
        id: FRAME_AS,
        icon: Icon::SaveAs,
        label: "frame-save-as",
        shortcut: None,
        act: |window, cx| window.dispatch_action(Box::new(SaveFrameAs), cx),
    }),
    Entry::Item(Item {
        id: COPY,
        icon: Icon::Copy,
        label: "file-copy",
        shortcut: Some("shortcut-copy"),
        act: |window, cx| window.dispatch_action(Box::new(CopyFile), cx),
    }),
    Entry::Item(Item {
        id: DELETE,
        icon: Icon::Trash,
        label: "file-delete",
        shortcut: Some("shortcut-delete"),
        act: |window, cx| window.dispatch_action(Box::new(DeleteFile), cx),
    }),
    Entry::Separator,
    Entry::Item(Item {
        id: SPEED,
        icon: Icon::Speed,
        label: "player-speed",
        shortcut: None,
        act: |window, cx| window.dispatch_action(Box::new(ChooseSpeed), cx),
    }),
    Entry::Separator,
    Entry::Item(Item {
        id: "more-open",
        icon: Icon::Open,
        label: "menu-open",
        shortcut: Some("shortcut-open"),
        act: |window, cx| window.dispatch_action(Box::new(OpenFiles), cx),
    }),
    Entry::Item(Item {
        id: SHOW,
        icon: Icon::Folder,
        label: "file-show",
        shortcut: None,
        act: |window, cx| window.dispatch_action(Box::new(ShowInFolder), cx),
    }),
    Entry::Item(Item {
        id: PRINT,
        icon: Icon::Print,
        label: "menu-print",
        shortcut: Some("shortcut-print"),
        act: |window, cx| window.dispatch_action(Box::new(PrintFile), cx),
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

/// The one of the editor, where nothing is done to the file until its edits are saved.
pub fn edit_menu(view: &FocusHandle, window: &mut Window, cx: &mut App) -> Entity<MenuButton> {
    let menu = more_menu(view, window, cx);
    menu.update(cx, |menu, _| {
        menu.leave_out(vec![SAVE, FRAME, FRAME_AS, COPY, DELETE, SPEED])
    });
    menu
}

/// The line between the buttons of a bar.
pub fn separator(cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .w(px(1.0))
        .h(px(SEPARATOR_HEIGHT))
        .mx(px(space::S4))
        .bg(Theme::of(cx).colours.line)
}

/// Whether the file can be edited.
pub enum Editable {
    Now,
    /// Not until it is open.
    Waiting,
    /// It never can, because of this.
    Never(SharedString),
}

/// The button that edits the file. `unseen` if the view hides its controls for now.
pub fn edit_button(view: &FocusHandle, editable: Editable, unseen: bool, cx: &App) -> IconButton {
    let button = IconButton::new("edit", Icon::Edit, t(cx, "edit-name")).unseen(unseen);
    let button = match editable {
        Editable::Never(reason) => return button.impossible(reason),
        Editable::Waiting => button.disabled(true),
        Editable::Now => button,
    };
    let view = view.clone();
    button
        .shortcut(t(cx, "shortcut-edit"))
        .on_click(move |event: &ClickEvent, window, cx| {
            // The pointer does not leave the focus on it, so that the keys go on being those of the view.
            if !event.is_keyboard() {
                window.focus(&view, cx);
            }
            window.dispatch_action(Box::new(EditFile), cx);
        })
}

/// Whether the file can be copied and deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edits {
    Allowed,
    /// Not until it is open.
    Waiting,
    /// It could not be opened.
    Never,
}

/// The end of a title bar.
pub struct Acts<'a> {
    /// The focus of the view.
    pub view: &'a FocusHandle,
    /// The one that edits the file, if it can be.
    pub edit: Option<IconButton>,
    pub info: IconButton,
    pub more: &'a Entity<MenuButton>,
    pub edits: Edits,
    /// The file is in its folder.
    pub can_show: bool,
    /// It is an image, or may turn out to be one.
    pub can_save: bool,
    /// It is an image, and it is on screen.
    pub can_print: bool,
    /// It is a video, and it is on screen.
    pub can_frame: bool,
    /// How fast it plays, if it is something that plays.
    pub speed: Option<SharedString>,
    /// The view hides its controls for now.
    pub unseen: bool,
}

impl Acts<'_> {
    pub fn bar(self, window: &Window, cx: &mut App) -> impl IntoElement + use<> {
        let is_narrow = is_narrow(window);
        let mut left_out = Vec::new();
        if !is_narrow || self.edits != Edits::Allowed {
            left_out.extend([SAVE, FRAME, COPY, DELETE]);
        }
        if !self.can_save {
            left_out.push(SAVE);
        }
        if !self.can_frame {
            left_out.extend([FRAME, FRAME_AS]);
        }
        if !self.can_print {
            left_out.push(PRINT);
        }
        if !self.can_show {
            left_out.push(SHOW);
        }
        if !is_narrow || self.speed.is_none() {
            left_out.push(SPEED);
        }
        let values = self.speed.map(|speed| (SPEED, speed));
        self.more.update(cx, |more, _| {
            more.leave_out(left_out);
            more.set_values(values.into_iter().collect());
        });
        let buttons = (!is_narrow && self.edits != Edits::Never).then(|| {
            let button = |id, icon, label, shortcut, action: fn() -> Box<dyn Action>| {
                let view = self.view.clone();
                IconButton::new(id, icon, t(cx, label))
                    .shortcut(t(cx, shortcut))
                    .disabled(self.edits == Edits::Waiting)
                    .unseen(self.unseen)
                    .on_click(move |event: &ClickEvent, window, cx| {
                        // The pointer does not leave the focus on it, so that the keys go on being those of the view.
                        if !event.is_keyboard() {
                            window.focus(&view, cx);
                        }
                        window.dispatch_action(action(), cx);
                    })
            };
            let save = self.can_save.then(|| {
                button(
                    "save-as",
                    Icon::SaveAs,
                    "file-save-as",
                    "shortcut-save",
                    || Box::new(SaveAs),
                )
            });
            let frame = self.can_frame.then(|| {
                button(
                    "save-frame",
                    Icon::Frame,
                    "frame-save",
                    "shortcut-save-frame",
                    || Box::new(SaveFrame),
                )
            });
            let others = [
                button("copy", Icon::Copy, "file-copy", "shortcut-copy", || {
                    Box::new(CopyFile)
                }),
                button(
                    "delete",
                    Icon::Trash,
                    "file-delete",
                    "shortcut-delete",
                    || Box::new(DeleteFile),
                ),
            ];
            let first = save.into_iter().chain(frame);
            first.chain(others).collect::<Vec<_>>()
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .children(self.edit)
            .when_some(buttons, |bar, buttons| {
                bar.children(buttons).child(separator(cx))
            })
            .child(self.info)
            .child(self.more.clone())
    }
}
