//! The theme, the accent and the language of every window: those that the user chose, or those of Windows.

use std::sync::mpsc::{self, Sender};
use std::thread;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, Context, Global, Window, WindowAppearance};
use leview_core::settings::{AccentChoice, LanguageChoice, Preset, ThemeChoice};
use leview_core::trace;
use leview_win::appearance::AccentWatch;

use crate::i18n::{Language, Texts};
use crate::preferences::Preferences;
use crate::ui::tokens::{Mode, Theme, preset};

/// What Windows has.
pub struct System {
    pub mode: Mode,
    pub language: Language,
    /// Until it is known, the first accent of Leview is used.
    pub accent: Option<u32>,
}

impl Global for System {}

/// The accents of Windows, from before there is anyone to use them.
pub struct Accents {
    accents: UnboundedReceiver<u32>,
    /// Without it, the thread ends.
    alive: Sender<()>,
}

impl Accents {
    pub fn start() -> Self {
        let (sender, accents) = unbounded();
        let (alive, until) = mpsc::channel::<()>();
        // If there is no thread, Leview does not know the accent of Windows.
        let _ = thread::Builder::new()
            .name("accent".to_owned())
            .spawn(move || {
                let watch = AccentWatch::start(move |accent| {
                    let _ = sender.unbounded_send(accent);
                });
                match watch {
                    Ok(_watch) => {
                        let _ = until.recv();
                    }
                    Err(error) => trace::failure("accent_failed", &error),
                }
            });
        Self { accents, alive }
    }

    /// Follows them until Leview ends.
    pub fn follow(self, cx: &mut App) {
        let Self { mut accents, alive } = self;
        while let Ok(accent) = accents.try_recv() {
            cx.global_mut::<System>().accent = Some(accent);
        }
        apply(cx);
        cx.spawn(async move |cx| {
            let _alive = alive;
            while let Ok(accent) = accents.recv().await {
                cx.update(|cx| {
                    cx.global_mut::<System>().accent = Some(accent);
                    apply(cx);
                });
            }
        })
        .detach();
    }
}

/// A window tells whether Windows is in light or in dark, from before its first frame: that may have changed while there was
/// no window to tell it.
pub fn follow_from<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    follow_windows(window.appearance(), cx);
    cx.observe_window_appearance(window, |_, window, cx| {
        follow_windows(window.appearance(), cx);
    })
    .detach();
}

/// Windows has changed between light and dark.
pub fn follow_windows(appearance: WindowAppearance, cx: &mut App) {
    cx.global_mut::<System>().mode = Mode::from(appearance);
    apply(cx);
}

/// The accent that the settings say, as `0xRRGGBB`.
pub fn accent(cx: &App) -> u32 {
    match Preferences::of(cx).accent {
        AccentChoice::Preset { name } => preset(name),
        AccentChoice::Custom { hex } => hex,
        AccentChoice::Windows => cx
            .global::<System>()
            .accent
            .unwrap_or(preset(Preset::default())),
    }
}

/// Draws every window again if the settings or Windows have changed what they look like.
pub fn apply(cx: &mut App) {
    let settings = Preferences::of(cx);
    let system = cx.global::<System>();
    let mode = match settings.theme {
        ThemeChoice::Light => Mode::Light,
        ThemeChoice::Dark => Mode::Dark,
        ThemeChoice::System => system.mode,
    };
    let language = match settings.language {
        LanguageChoice::Spanish => Language::Spanish,
        LanguageChoice::English => Language::English,
        LanguageChoice::System => system.language,
    };
    let theme = Theme::new(mode, accent(cx));
    let is_new_theme = theme != Theme::of(cx);
    let is_new_language = language != cx.global::<Texts>().language();
    if is_new_theme {
        cx.set_global(theme);
    }
    if is_new_language {
        cx.set_global(Texts::new(language));
    }
    if is_new_theme || is_new_language {
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::app;

    #[gpui::test]
    fn each_choice_is_used_at_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            app::init(Language::Spanish, cx);
            let look = |cx: &App| (Theme::of(cx), cx.global::<Texts>().language());
            let teal = preset(Preset::Teal);
            assert_eq!(look(cx), (Theme::new(Mode::Light, teal), Language::Spanish));

            Preferences::change(cx, |settings| {
                settings.theme = ThemeChoice::Dark;
                settings.language = LanguageChoice::English;
                settings.accent = AccentChoice::Custom { hex: 0xFFF7C2 };
            });
            let chosen = (Theme::new(Mode::Dark, 0xFFF7C2), Language::English);
            assert_eq!(look(cx), chosen);
            // Windows does not change what the user chose.
            follow_windows(WindowAppearance::Light, cx);
            cx.global_mut::<System>().accent = Some(0x8764B8);
            apply(cx);
            assert_eq!(look(cx), chosen);

            Preferences::change(cx, |settings| {
                settings.theme = ThemeChoice::System;
                settings.language = LanguageChoice::System;
                settings.accent = AccentChoice::Windows;
            });
            let windows = (Theme::new(Mode::Light, 0x8764B8), Language::Spanish);
            assert_eq!(look(cx), windows);
            follow_windows(WindowAppearance::Dark, cx);
            assert_eq!(look(cx).0, Theme::new(Mode::Dark, 0x8764B8));
        });
    }

    /// While there are no windows, nobody says that Windows has changed.
    #[gpui::test]
    fn a_new_window_has_the_theme_that_windows_has_now(cx: &mut TestAppContext) {
        cx.update(|cx| {
            app::init(Language::English, cx);
            // Windows is in light, as the windows of the tests say.
            follow_windows(WindowAppearance::Dark, cx);
            assert_eq!(Theme::of(cx).mode, Mode::Dark);
            app::open(Vec::new(), app::Origin::Outside, cx);
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| Theme::of(cx).mode), Mode::Light);
        cx.update(|cx| {
            follow_windows(WindowAppearance::Dark, cx);
            crate::windows::settings::open(cx);
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| Theme::of(cx).mode), Mode::Light);
    }

    #[gpui::test]
    fn the_accent_of_windows_is_followed(cx: &mut TestAppContext) {
        let (sender, accents) = unbounded();
        let (alive, _until) = mpsc::channel();
        sender.unbounded_send(0x8764B8).unwrap();
        cx.update(|cx| {
            app::init(Language::English, cx);
            Preferences::change(cx, |settings| settings.accent = AccentChoice::Windows);
            assert_eq!(accent(cx), preset(Preset::Teal), "it is not known yet");
            Accents { accents, alive }.follow(cx);
            assert_eq!(Theme::of(cx), Theme::new(Mode::Light, 0x8764B8));
        });
        sender.unbounded_send(0x107C10).unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(Theme::of(cx), Theme::new(Mode::Light, 0x107C10)));
    }
}
