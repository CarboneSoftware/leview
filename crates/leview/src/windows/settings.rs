//! The settings, which every window follows at once. There is only one window with them. Design: `settings-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, Global,
    InteractiveElement, IntoElement, ParentElement, Render, Role, ScrollHandle, SharedString, Size,
    StatefulInteractiveElement, Styled, Subscription, Window, WindowOptions, div, px, text,
};
use leview_core::queue::Repeat;
use leview_core::reopen::{Kind, Reopened};
use leview_core::settings::{AccentChoice, LanguageChoice, Preset, ThemeChoice};
use leview_core::trace;

use super::licences::LicencesView;
use super::{APP_NAME, default_app, options_again, place_of, updates, window_options};
use crate::app::{FocusNext, FocusPrevious};
use crate::appearance::{self, follow_from};
use crate::background::{self, Trouble};
use crate::default_app::DefaultApp;
use crate::history::VideoHistory;
use crate::i18n::{Texts, t};
use crate::opening::received;
use crate::preferences::Preferences;
use crate::ui::button::{Button, IconButton};
use crate::ui::choice::{Custom, Segments, Swatches};
use crate::ui::colour_picker::{ColourPicker, Picked};
use crate::ui::frame::{TitleBar, WindowFrame, bring_to_front, repeat_activation};
use crate::ui::icon::{Icon, icon};
use crate::ui::link::Link;
use crate::ui::scroll::scrolled_by;
use crate::ui::switch::Switch;
use crate::ui::tokens::{CAPTION, STRONG, StyledText, Theme, colour, preset, space};

const SIZE: Size<f32> = Size {
    width: 840.0,
    height: 924.0,
};
/// In a narrower window, the name of each section goes over it.
const NARROW: f32 = 640.0;
const NAME_WIDTH: f32 = 176.0;
const SEGMENTS_WIDTH: f32 = 360.0;
const SECTION_PADDING: f32 = 20.0;
const STATUS_ICON: f32 = 18.0;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const VERSION: &str = env!("LEVIEW_VERSION");

const THEMES: [(ThemeChoice, &str); 3] = [
    (ThemeChoice::Light, "theme-light"),
    (ThemeChoice::Dark, "theme-dark"),
    (ThemeChoice::System, "theme-system"),
];
const LANGUAGES: [(LanguageChoice, &str); 3] = [
    (LanguageChoice::System, "language-system"),
    (LanguageChoice::Spanish, "language-spanish"),
    (LanguageChoice::English, "language-english"),
];

/// The key of the name of each accent, which is also its identifier.
const fn name_of(accent: Preset) -> &'static str {
    match accent {
        Preset::Teal => "accent-teal",
        Preset::Blue => "accent-blue",
        Preset::Violet => "accent-violet",
        Preset::Magenta => "accent-magenta",
        Preset::Red => "accent-red",
        Preset::Orange => "accent-orange",
        Preset::Olive => "accent-olive",
        Preset::Green => "accent-green",
        Preset::Graphite => "accent-graphite",
    }
}

/// The window is on its way, so that nobody asks for another one.
struct Opening;

impl Global for Opening {}

/// Opens the settings, or brings their window to the front if there is one.
pub fn open(cx: &mut App) {
    open_as(window_options(SIZE, title(cx), cx), cx);
}

/// Opens them where they were before an update.
pub fn open_again(was: &Reopened, cx: &mut App) {
    open_as(options_again(was, SIZE, title(cx), cx), cx);
}

fn open_as(options: WindowOptions, cx: &mut App) {
    let mut windows = cx.windows().into_iter();
    if let Some(window) = windows.find_map(|window| window.downcast::<SettingsWindow>()) {
        let shown = window.update(cx, |_, window, _| {
            window.activate_window();
            bring_to_front(window);
        });
        if let Err(error) = shown {
            trace::failure("window_failed", &error);
        }
        return;
    }
    if cx.has_global::<Opening>() {
        return;
    }
    cx.set_global(Opening);
    let opening = cx.open_window(options, |window, cx| {
        cx.new(|cx| SettingsWindow::new(window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opening.await {
            trace::failure("window_failed", &error);
        }
        cx.update(|cx| cx.remove_global::<Opening>());
    })
    .detach();
}

fn title(cx: &App) -> SharedString {
    format!("{} - {APP_NAME}", t(cx, "settings-title")).into()
}

pub struct SettingsWindow {
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// While a colour of the user is chosen.
    picker: Option<(Entity<ColourPicker>, Subscription)>,
    /// The accent to go back to when that of Windows is not used any more.
    before_windows: AccentChoice,
    licences: Option<Entity<LicencesView>>,
    /// Whether there are videos to forget. It is not known until the disk answers.
    has_history: bool,
    /// How the history was left after the user cleared it here.
    cleared: Option<bool>,
}

impl SettingsWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        follow_from(window, cx);
        repeat_activation(window);
        // The user may come back from choosing another application in Windows Settings.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                DefaultApp::ask(cx);
                // A video may have been closed since then.
                this.look_at_history(cx);
            }
        })
        .detach();
        cx.observe_global::<DefaultApp>(|_, cx| cx.notify())
            .detach();
        DefaultApp::ask(cx);
        // Not while it is drawn: Windows would leave the title as it was.
        cx.observe_global_in::<Texts>(window, |_, window, cx| window.set_window_title(&title(cx)))
            .detach();
        // The control that had it may be gone.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            focus,
            scroll: ScrollHandle::new(),
            picker: None,
            before_windows: AccentChoice::default(),
            licences: None,
            has_history: false,
            cleared: None,
        };
        this.look_at_history(cx);
        this.follow_accent(window, cx);
        this
    }

    /// How to open it again after an update.
    pub fn as_it_is(&self, window: &Window) -> Reopened {
        let (bounds, is_maximised) = place_of(window);
        Reopened {
            kind: Kind::Settings,
            files: Vec::new(),
            current: 0,
            position_ms: 0,
            bounds,
            is_maximised,
            order: None,
            repeat: Repeat::Off,
        }
    }

    /// Shows the picker only while a colour of the user is chosen, and with that colour.
    fn follow_accent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let AccentChoice::Custom { hex } = Preferences::of(cx).accent else {
            self.picker = None;
            return;
        };
        if let Some((picker, _)) = &self.picker {
            picker.update(cx, |picker, cx| picker.follow(hex, cx));
            return;
        }
        let picker = ColourPicker::new(hex, window, cx);
        let picked = cx.subscribe_in(&picker, window, |this, _, Picked(hex), window, cx| {
            this.choose_accent(AccentChoice::Custom { hex: *hex }, window, cx);
        });
        self.picker = Some((picker, picked));
    }

    fn choose_accent(&mut self, accent: AccentChoice, window: &mut Window, cx: &mut Context<Self>) {
        Preferences::change(cx, |settings| settings.accent = accent);
        self.follow_accent(window, cx);
        cx.notify();
    }

    fn use_windows_accent(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let accent = if on {
            self.before_windows = Preferences::of(cx).accent;
            AccentChoice::Windows
        } else {
            self.before_windows
        };
        self.choose_accent(accent, window, cx);
    }

    fn show_licences(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.licences = shown.then(|| LicencesView::new(cx));
        // The button that was pressed goes away.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn theme(&self, cx: &mut Context<Self>) -> Div {
        let chosen = Preferences::of(cx).theme;
        let place = THEMES.iter().position(|(theme, _)| *theme == chosen);
        let choice = Segments::new(
            "theme",
            t(cx, "settings-theme"),
            THEMES.map(|(_, name)| (name, t(cx, name))).into(),
            place.unwrap_or_default(),
            |place, _, cx| {
                Preferences::change(cx, |settings| settings.theme = THEMES[place].0);
            },
        );
        div().max_w(px(SEGMENTS_WIDTH)).child(choice)
    }

    fn language(&self, cx: &mut Context<Self>) -> Div {
        let chosen = Preferences::of(cx).language;
        let place = LANGUAGES
            .iter()
            .position(|(language, _)| *language == chosen);
        let choice = Segments::new(
            "language",
            t(cx, "settings-language"),
            LANGUAGES.map(|(_, name)| (name, t(cx, name))).into(),
            place.unwrap_or_default(),
            |place, _, cx| {
                Preferences::change(cx, |settings| settings.language = LANGUAGES[place].0);
            },
        );
        div().max_w(px(SEGMENTS_WIDTH)).child(choice)
    }

    fn accent(&self, cx: &mut Context<Self>) -> Div {
        let accent = Preferences::of(cx).accent;
        let colours = Preset::ALL.map(|accent| {
            let name = name_of(accent);
            (name, t(cx, name), colour(preset(accent)))
        });
        let chosen = match accent {
            AccentChoice::Preset { name } => Preset::ALL.iter().position(|this| *this == name),
            AccentChoice::Custom { .. } => Some(Preset::ALL.len()),
            AccentChoice::Windows => None,
        };
        let custom = Custom {
            id: "accent-custom",
            label: t(cx, "accent-custom"),
        };
        let this = cx.weak_entity();
        let swatches = Swatches::new(
            "accent",
            t(cx, "settings-accent"),
            colours.into(),
            custom,
            chosen,
            move |place, window, cx| {
                let accent = Preset::ALL.get(place).map_or_else(
                    // It begins with the colour that there is, and the user changes it.
                    || AccentChoice::Custom {
                        hex: appearance::accent(cx),
                    },
                    |name| AccentChoice::Preset { name: *name },
                );
                let _ = this.update(cx, |this, cx| this.choose_accent(accent, window, cx));
            },
        );
        let this = cx.weak_entity();
        let windows = Switch::new(
            "accent-windows",
            t(cx, "accent-windows"),
            accent == AccentChoice::Windows,
            move |on, window, cx| {
                let _ = this.update(cx, |this, cx| this.use_windows_accent(on, window, cx));
            },
        );
        div()
            .flex()
            .flex_col()
            .gap(px(space::S12))
            .child(swatches)
            .children(self.picker.as_ref().map(|(picker, _)| picker.clone()))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(space::S16))
                    .child(div().min_w_0().child(t(cx, "accent-windows")))
                    .child(windows),
            )
    }

    fn look_at_history(&self, cx: &mut Context<Self>) {
        let is_empty = VideoHistory::of(cx).is_empty();
        cx.spawn(async move |this, cx| {
            let Ok(is_empty) = received(is_empty.await) else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.has_history = !is_empty;
                if !is_empty {
                    // It is not true any more.
                    this.cleared = this.cleared.filter(|is_done| !is_done);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cleared = VideoHistory::of(cx).clear();
        cx.spawn_in(window, async move |this, cx| {
            let is_done = received(cleared.await).is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.cleared = Some(is_done);
                this.has_history = !is_done;
                if is_done {
                    // The button is of no use any more.
                    window.focus(&this.focus, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn history(&self, cx: &mut Context<Self>) -> Div {
        let colours = Theme::of(cx).colours;
        let label = t(cx, "history-remember");
        let remember = Switch::new(
            "history-remember",
            label.clone(),
            Preferences::of(cx).video_history,
            |on, _, cx| {
                Preferences::change(cx, |settings| settings.video_history = on);
                // A video may be offering to go on from where it was.
                cx.refresh_windows();
            },
        );
        let clear = Button::new("history-clear", t(cx, "history-clear"))
            .disabled(!self.has_history)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.clear_history(window, cx);
            }));
        let status = self.cleared.map(|is_done| {
            let (text, image, tone) = if is_done {
                ("history-cleared", Icon::Check, colours.success)
            } else {
                ("history-not-cleared", Icon::Warning, colours.warning)
            };
            let text = t(cx, text);
            div()
                .id("history-status")
                .debug_selector(|| "history-status".to_owned())
                .role(Role::Status)
                .accessibility_id("history-status")
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap(px(space::S4))
                .min_w_0()
                .child(icon(image, STATUS_ICON, tone))
                .child(div().min_w_0().child(text))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::S12))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(space::S16))
                    .child(
                        div().min_w_0().child(label).child(
                            div()
                                .text(CAPTION)
                                .text_color(colours.text_2)
                                .child(text!(t(cx, "history-explanation"))),
                        ),
                    )
                    .child(remember),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S12))
                    .child(clear)
                    .children(status),
            )
    }

    fn background(&self, cx: &mut Context<Self>) -> Div {
        let colours = Theme::of(cx).colours;
        let label = t(cx, "background-keep");
        let keep = Switch::new(
            "background-keep",
            label.clone(),
            Preferences::of(cx).background,
            |on, _, cx| background::choose(on, cx),
        );
        let status = background::trouble(cx).map(|trouble| {
            let text = match trouble {
                Trouble::NotAdded => "background-not-added",
                Trouble::NotRemoved => "background-not-removed",
            };
            let text = t(cx, text);
            div()
                .id("background-status")
                .debug_selector(|| "background-status".to_owned())
                .role(Role::Status)
                .accessibility_id("background-status")
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap(px(space::S4))
                .min_w_0()
                .child(icon(Icon::Warning, STATUS_ICON, colours.warning))
                .child(div().min_w_0().child(text))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::S12))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(space::S16))
                    .child(
                        div().min_w_0().child(label).child(
                            div()
                                .text(CAPTION)
                                .text_color(colours.text_2)
                                .child(text!(t(cx, "background-explanation"))),
                        ),
                    )
                    .child(keep),
            )
            .children(status)
    }

    fn about(&self, cx: &mut Context<Self>) -> Div {
        let version = SharedString::from(format!("{APP_NAME} {VERSION}"));
        let maker = t(cx, "about-maker");
        // A screen reader reads the whole text, and it is copied as one.
        let line = |id: &'static str, text: SharedString| {
            div()
                .id(id)
                .debug_selector(|| id.to_owned())
                .role(Role::Label)
                .accessibility_id(id)
                .aria_value(text.clone())
                .child(text)
        };
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap(px(space::S12))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(space::S4))
                    .child(line("about-version", version).tabular())
                    .child(
                        line("about-maker", maker)
                            .text(CAPTION)
                            .text_color(Theme::of(cx).colours.text_2),
                    )
                    .child(div().pt(px(space::S4)).child(Link::new(
                        "about-repository",
                        REPOSITORY.trim_start_matches("https://").into(),
                        |cx| cx.open_url(REPOSITORY),
                    ))),
            )
            .child(
                Button::new("about-licences", t(cx, "about-licences")).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.show_licences(true, window, cx),
                )),
            )
    }

    fn sections(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_narrow = window.viewport_size().width < px(NARROW);
        let line = Theme::of(cx).colours.line;
        let contents = [
            ("settings-theme", self.theme(cx)),
            ("settings-accent", self.accent(cx)),
            ("settings-language", self.language(cx)),
            ("settings-default", default_app::section(cx)),
            ("settings-background", self.background(cx)),
            ("settings-history", self.history(cx)),
            ("settings-updates", updates::section(cx)),
            ("settings-about", self.about(cx)),
        ];
        let last = contents.len() - 1;
        let sections = contents
            .into_iter()
            .enumerate()
            .map(|(place, (name, content))| {
                let heading = div()
                    .id(name)
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(t(cx, name))
                    .flex_none()
                    .text(STRONG)
                    .when(!is_narrow, |heading| heading.w(px(NAME_WIDTH)))
                    .child(t(cx, name));
                div()
                    .flex()
                    .flex_none()
                    .when(is_narrow, |section| section.flex_col())
                    .gap(px(space::S24))
                    .py(px(SECTION_PADDING))
                    .when(place < last, |section| {
                        section.border_b_1().border_color(line)
                    })
                    .child(heading)
                    .child(content.min_w_0().map(|content| {
                        if is_narrow {
                            content.w_full()
                        } else {
                            content.flex_1()
                        }
                    }))
            })
            .collect::<Vec<_>>();
        // The focus may go to a control that is out of view.
        let scroll = self.scroll.clone();
        scrolled_by(scroll, "settings", None, false, window, cx, |area| {
            area.debug_selector(|| "settings".to_owned())
                .flex()
                .flex_col()
                .size_full()
                .px(px(space::S24))
                .pb(px(space::S8))
                .children(sections)
        })
        .into_any_element()
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bar, body) = match &self.licences {
            None => (
                TitleBar::new(t(cx, "settings-title")),
                self.sections(window, cx),
            ),
            Some(licences) => {
                let back = IconButton::new("licences-back", Icon::Previous, t(cx, "licences-back"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.show_licences(false, window, cx);
                    }));
                (
                    TitleBar::new(t(cx, "about-licences")).back(back),
                    licences.clone().into_any_element(),
                )
            }
        };
        div()
            .track_focus(&self.focus)
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .size_full()
            .child(WindowFrame::new(bar, body))
    }
}

#[cfg(test)]
mod tests;
