//! The frame of every window: Leview draws the title bar, and Windows moves, snaps and closes it.

use std::num::NonZeroIsize;

use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, AnyElement, App, ClickEvent, Div, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    WindowControlArea, div, px, text,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::button::IconButton;
use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::icon::{Icon, icon};
use super::tokens::{BODY, CAPTION, STRONG, StyledText, Theme, size, space};
use crate::i18n::t;

/// Width of the minimise, maximise and close buttons, in design pixels.
const CONTROL_WIDTH: f32 = 46.0;
/// What the three take with what is before them.
pub const CONTROLS_WIDTH: f32 = 3.0 * CONTROL_WIDTH + 2.0 * space::S4;
/// Size of their icons.
const CONTROL_ICON: f32 = 16.0;
/// Their focus ring is drawn inside, because they touch the edge of the window.
const CONTROL_RING: f32 = -1.0;

/// The part of a window below its title bar, with something in the middle.
pub fn stage(cx: &App) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .bg(Theme::of(cx).colours.stage)
}

/// A title bar with a view below it, which takes the rest of the window.
#[derive(IntoElement)]
pub struct WindowFrame {
    bar: TitleBar,
    body: AnyElement,
}

impl WindowFrame {
    pub fn new(bar: TitleBar, body: impl IntoElement) -> Self {
        Self {
            bar,
            body: body.into_any_element(),
        }
    }
}

impl RenderOnce for WindowFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(colours.surface)
            .text(BODY)
            .text_color(colours.text)
            .child(self.bar)
            .child(div().flex().flex_1().min_h_0().child(self.body))
    }
}

/// The name of what is in the window, and the buttons of the window.
#[derive(IntoElement)]
pub struct TitleBar {
    title: SharedString,
    note: Option<SharedString>,
    back: Option<IconButton>,
    notice: Option<AnyElement>,
    actions: Option<AnyElement>,
}

impl TitleBar {
    pub fn new(title: SharedString) -> Self {
        Self {
            title,
            note: None,
            back: None,
            notice: None,
            actions: None,
        }
    }

    /// A button before the name, to leave what is on screen.
    pub fn back(mut self, button: IconButton) -> Self {
        self.back = Some(button);
        self
    }

    /// Something about the file, after its name.
    pub fn note(mut self, note: SharedString) -> Self {
        self.note = Some(note);
        self
    }

    /// Something with controls just after the name, if there is anything to say.
    pub fn notice(mut self, notice: Option<impl IntoElement>) -> Self {
        self.notice = notice.map(IntoElement::into_any_element);
        self
    }

    /// What goes before the buttons of the window.
    pub fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_back = self.back.is_some();
        let has_notice = self.notice.is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .h(px(size::TITLE_BAR))
            .when(self.back.is_some(), |bar| bar.pl(px(space::S4)))
            .children(self.back)
            .child(
                // Only this part moves the window. GPUI takes the first area under the pointer, so an area
                // around the buttons would hide theirs.
                div()
                    .flex()
                    .when(!has_notice, |name| name.flex_1())
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .when(!has_back, |bar| bar.pl(px(space::S16)))
                    .window_control_area(WindowControlArea::Drag)
                    .gap(px(space::S12))
                    .child(
                        div()
                            .when(self.note.is_none() && !has_notice, |name| name.flex_1())
                            .min_w_0()
                            .truncate()
                            .text(STRONG)
                            .child(text!(self.title)),
                    )
                    .children(self.note.map(|note| {
                        div()
                            .flex_none()
                            .text(CAPTION)
                            .text_color(Theme::of(cx).colours.text_2)
                            .child(text!(note))
                    })),
            )
            .children(self.notice.map(|notice| {
                // It is the name what gives its room.
                let place = div().flex_none().ml(px(space::S8));
                place.child(notice)
            }))
            .when(has_notice, |bar| {
                let rest = div().flex_1().h_full();
                bar.child(rest.window_control_area(WindowControlArea::Drag))
            })
            .children(self.actions)
            .child(div().flex().flex_none().ml(px(space::S4)).children(
                WindowControl::ALL.map(|control| control.render(window, cx).into_any_element()),
            ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowControl {
    Minimise,
    Maximise,
    Close,
}

impl WindowControl {
    const ALL: [Self; 3] = [Self::Minimise, Self::Maximise, Self::Close];

    /// The part of the frame that Windows takes it for. With it, snap layouts appear over maximise.
    const fn area(self) -> WindowControlArea {
        match self {
            Self::Minimise => WindowControlArea::Min,
            Self::Maximise => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Minimise => "window-minimise",
            Self::Maximise => "window-maximise",
            Self::Close => "window-close",
        }
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let (label, image) = match self {
            Self::Minimise => ("window-minimise", Icon::WindowMinimise),
            Self::Maximise if window.is_maximized() => ("window-restore", Icon::WindowRestore),
            Self::Maximise => ("window-maximise", Icon::WindowMaximise),
            Self::Close => ("window-close", Icon::WindowClose),
        };
        let (hover, hover_icon) = match self {
            Self::Close => (colours.close_hover, colours.on_danger),
            _ => (colours.hover, colours.text),
        };
        let focus = focus_handle(self.id(), TabOrder::WindowControls, window, cx);
        div()
            .id(self.id())
            .debug_selector(|| self.id().to_owned())
            .group(self.id())
            .role(Role::Button)
            .accessibility_id(self.id())
            .aria_label(t(cx, label))
            .window_control_area(self.area())
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(CONTROL_WIDTH))
            .h(px(size::TITLE_BAR))
            .hover(move |style| style.bg(hover))
            .on_a11y_action(AccessibleAction::Click, move |_, window, _| {
                self.activate(window)
            })
            .on_click(move |event, window, _| {
                // Windows itself acts on the mouse, because these are parts of its frame.
                if !matches!(event, ClickEvent::Mouse(_)) {
                    self.activate(window);
                }
            })
            .child(
                icon(image, CONTROL_ICON, colours.text)
                    .group_hover(self.id(), move |style| style.text_color(hover_icon)),
            )
            .children(focus_ring(&focus, CONTROL_RING, 0.0, window, cx))
    }

    fn activate(self, window: &mut Window) {
        match self {
            Self::Minimise => window.minimize_window(),
            Self::Maximise if window.is_maximized() => {
                // GPUI can maximise a window, but not return it to its size.
                if let Some(handle) = native_handle(window) {
                    leview_win::window::restore(handle);
                }
            }
            Self::Maximise => window.zoom_window(),
            // As Alt+F4 does, because the window may have to ask something first.
            Self::Close => match native_handle(window) {
                Some(handle) => leview_win::window::close(handle),
                None => window.remove_window(),
            },
        }
    }
}

/// Puts a window in front of those of other programs, if Windows lets it.
pub fn bring_to_front(window: &Window) {
    if let Some(handle) = native_handle(window) {
        leview_win::window::bring_to_front(handle);
    }
}

/// GPUI misses that a window is in front if Windows says it before the window can answer to screen readers. They would then
/// hear nothing of the focus until the user went to another window and back, so it is said again when there is a frame.
pub fn repeat_activation(window: &Window) {
    let Some(handle) = native_handle(window) else {
        return;
    };
    window.on_next_frame(move |_, cx| {
        // Out of here, because the window is in use.
        cx.spawn(async move |_| leview_win::window::repeat_activation(handle))
            .detach();
    });
}

pub fn native_handle(window: &Window) -> Option<NonZeroIsize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd),
        _ => None,
    }
}
