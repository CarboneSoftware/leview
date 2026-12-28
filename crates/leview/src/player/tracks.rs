//! The menu with the sounds and the subtitles of a video, and that of the speed, which songs have too. Design:
//! `video-player-tracks-*` and `*-speed-*`.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Entity, FocusHandle, PathPromptOptions, SharedString, WeakEntity, Window, actions,
};
use leview_core::formats::SUBTITLES;
use leview_core::ipc::{Track, TrackKind};
use leview_core::trace;

use super::playback::{Playback, Speed};
use crate::i18n::{Texts, t, t_with};
use crate::info::source::{Languages, language_of};
use crate::numbers::decimal;
use crate::ui::bar_menu::{Act, BarMenu, Line, Look, Place};
use crate::ui::icon::Icon;

actions!(player, [ChooseSpeed]);

const TRACKS: Look = Look {
    id: "tracks",
    icon: Icon::Tracks,
    label: "tracks-title",
    width: 288.0,
    line: 36.0,
    place: Place::End,
};

const SPEED: Look = Look {
    id: "speed",
    icon: Icon::Speed,
    label: "player-speed",
    width: 144.0,
    line: 32.0,
    place: Place::Over,
};

/// `view` is the focus of the view where it is.
pub fn tracks_menu(
    playback: &Entity<Playback>,
    view: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Entity<BarMenu> {
    let playback = playback.downgrade();
    BarMenu::new(TRACKS, view, move |cx| tracks(&playback, cx), window, cx)
}

pub fn speed_menu(
    playback: &Entity<Playback>,
    view: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Entity<BarMenu> {
    let playback = playback.downgrade();
    BarMenu::new(SPEED, view, move |cx| speeds(&playback, cx), window, cx)
}

/// `1.5x`.
pub fn speed_text(speed: Speed, cx: &App) -> SharedString {
    let value = decimal(speed.value(), 2, cx);
    t_with(cx, "player-speed-value", "value", value)
}

/// What is seen of the speed in the bar. Nothing if it is the usual one.
pub fn unusual_speed(playback: &Entity<Playback>, cx: &App) -> Option<SharedString> {
    let speed = playback.read(cx).speed();
    (speed != Speed::default()).then(|| speed_text(speed, cx))
}

/// The files that Leview reads subtitles from, as the user knows them.
pub fn subtitle_formats() -> String {
    SUBTITLES
        .map(|(extension, _)| extension.to_uppercase())
        .join(", ")
}

fn speeds(playback: &WeakEntity<Playback>, cx: &App) -> Vec<Line> {
    let Some(now) = playback.upgrade() else {
        return Vec::new();
    };
    let now = now.read(cx).speed();
    let choices = Speed::ALL.map(|speed| {
        let playback = playback.clone();
        Line::Choice {
            id: format!("speed-{}", speed.value()).into(),
            label: speed_text(speed, cx),
            chosen: speed == now,
            act: Rc::new(move |_, cx| {
                let _ = playback.update(cx, |playback, cx| playback.set_speed(speed, cx));
            }),
        }
    });
    let title = Line::Title(t(cx, "player-speed"));
    [title].into_iter().chain(choices).collect()
}

fn tracks(weak: &WeakEntity<Playback>, cx: &App) -> Vec<Line> {
    let Some(playback) = weak.upgrade() else {
        return Vec::new();
    };
    let playback = playback.read(cx);
    let texts = cx.global::<Texts>();
    let choose = |kind: TrackKind, id: Option<i64>| -> Act {
        let playback = weak.clone();
        Rc::new(move |_, cx| {
            let _ = playback.update(cx, |playback, cx| playback.choose_track(kind, id, cx));
        })
    };
    let of_kind = |kind: TrackKind, name: &'static str| {
        let tracks: Vec<_> = playback.tracks(kind).collect();
        let labels = labels(&tracks, playback.languages(), texts);
        let choices = tracks.into_iter().zip(labels);
        choices.map(move |(track, label)| Line::Choice {
            id: format!("{name}-{}", track.id).into(),
            label: label.into(),
            chosen: track.selected,
            act: choose(kind, Some(track.id)),
        })
    };

    let mut lines = Vec::new();
    if playback.tracks(TrackKind::Audio).next().is_some() {
        lines.push(Line::Title(t(cx, "tracks-audio")));
        lines.extend(of_kind(TrackKind::Audio, "audio"));
        lines.push(Line::Separator);
    }
    let has_subtitles = playback.has_subtitles_on();
    lines.push(Line::Title(t(cx, "tracks-subtitles")));
    lines.push(Line::Choice {
        id: "subtitle-none".into(),
        label: t(cx, "tracks-none"),
        chosen: !has_subtitles,
        act: choose(TrackKind::Subtitle, None),
    });
    lines.extend(of_kind(TrackKind::Subtitle, "subtitle"));
    let playback_to_add = weak.clone();
    lines.push(Line::Item {
        id: "subtitle-load".into(),
        icon: Icon::Open,
        label: t(cx, "tracks-load"),
        act: Rc::new(move |_, cx| load(playback_to_add.clone(), cx)),
    });
    // It would move nothing.
    if has_subtitles {
        let delay = |steps: i64| -> Act {
            let playback = weak.clone();
            Rc::new(move |_, cx| {
                let _ = playback.update(cx, |playback, cx| playback.delay_subtitles(steps, cx));
            })
        };
        lines.push(Line::Separator);
        lines.push(Line::Steps {
            label: t(cx, "tracks-delay"),
            value: delay_text(playback.delay_ms(), cx),
            less: ("subtitle-earlier", t(cx, "tracks-earlier"), delay(-1)),
            more: ("subtitle-later", t(cx, "tracks-later"), delay(1)),
        });
    }
    lines
}

/// `+0.5 s`.
fn delay_text(ms: i64, cx: &App) -> SharedString {
    let sign = if ms > 0 { "+" } else { "" };
    let value = format!("{sign}{}", decimal(ms as f64 / 1000.0, 1, cx));
    t_with(cx, "tracks-delay-value", "value", value)
}

/// Asks for a file of subtitles. Only the worker looks into it.
fn load(playback: WeakEntity<Playback>, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| match chosen.await {
        Ok(Ok(Some(paths))) => {
            if let Some(path) = paths.first() {
                let _ = playback.update(cx, |playback, _| playback.add_subtitles(path));
            }
        }
        Ok(Err(error)) => trace::failure("open_dialog_failed", &error),
        // Cancelled, or the window closed.
        Ok(Ok(None)) | Err(_) => {}
    })
    .detach();
}

/// What each track of a kind is called: its language, its title and its channels, as far as the file says them. Those
/// that would be the same have a number.
fn labels(tracks: &[&Track], languages: &Languages, texts: &Texts) -> Vec<String> {
    let mut labels: Vec<_> = tracks
        .iter()
        .enumerate()
        .map(|(place, track)| label(place, track, languages, texts))
        .collect();
    let mut counts = HashMap::new();
    for label in &labels {
        *counts.entry(label.clone()).or_insert(0) += 1;
    }
    let mut seen = HashMap::new();
    for label in &mut labels {
        if counts.get(label).is_some_and(|count| *count > 1) {
            let number = seen.entry(label.clone()).or_insert(0);
            *number += 1;
            label.push_str(&format!(" ({number})"));
        }
    }
    labels
}

fn label(place: usize, track: &Track, languages: &Languages, texts: &Texts) -> String {
    let language = language_of(track.language.as_ref(), languages, texts).cloned();
    let title = track.title.clone().filter(|title| {
        let is_same = |name: &String| name.to_lowercase() == title.to_lowercase();
        !language.as_ref().is_some_and(is_same)
    });
    let mut parts: Vec<_> = language.into_iter().chain(title).collect();
    if parts.is_empty() {
        let number = (place + 1).to_string();
        parts.push(
            texts
                .text_with("tracks-unnamed", [("number", number)])
                .into(),
        );
    }
    let channels = track.channels.map(|channels| match channels {
        1 => texts.text("info-mono").to_string(),
        2 => texts.text("info-stereo").to_string(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        count => texts
            .text_with("info-channel-count", [("count", count)])
            .to_string(),
    });
    // Many titles already say it.
    let is_new = |text: &String| !parts.iter().any(|part| part.contains(text));
    let channels = channels.filter(is_new);
    parts.extend(channels);
    let name = parts.join(" · ");
    if track.external {
        return texts
            .text_with("tracks-from-file", [("name", name)])
            .to_string();
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use crate::info::source::languages;

    fn track(kind: TrackKind, language: Option<&str>, title: Option<&str>) -> Track {
        Track {
            id: 1,
            kind,
            language: language.map(str::to_owned),
            title: title.map(str::to_owned),
            codec: None,
            channels: None,
            external: false,
            selected: false,
        }
    }

    fn named(tracks: &[Track], language: Language) -> Vec<String> {
        let codes = tracks.iter().filter_map(|track| track.language.as_ref());
        let tracks: Vec<_> = tracks.iter().collect();
        labels(&tracks, &languages(codes), &Texts::new(language))
    }

    /// FR-25/AC-1.
    #[test]
    fn a_track_is_called_as_its_language_or_its_title() {
        let sound = |language, title, channels| Track {
            channels: Some(channels),
            ..track(TrackKind::Audio, language, title)
        };
        let sounds = [
            sound(Some("eng"), None, 6),
            sound(Some("spa"), Some("español"), 2),
            sound(Some("eng"), Some("Director"), 1),
            sound(None, Some("Surround 7.1"), 8),
            sound(Some("und"), None, 3),
        ];
        assert_eq!(
            named(&sounds, Language::Spanish),
            [
                "Inglés · 5.1",
                "Español · Estéreo",
                "Inglés · Director · Mono",
                "Surround 7.1",
                "Pista 5 · 3 canales"
            ]
        );
        assert_eq!(named(&sounds, Language::English)[0], "English · 5.1");
    }

    #[test]
    fn subtitles_say_where_they_come_from_and_which_one_is_which() {
        let inside = track(TrackKind::Subtitle, Some("eng"), None);
        let outside = Track {
            external: true,
            ..track(TrackKind::Subtitle, Some("spa"), None)
        };
        let all = [inside.clone(), inside, outside];
        assert_eq!(
            named(&all, Language::English),
            ["English (1)", "English (2)", "Spanish (from file)"]
        );
        assert_eq!(named(&all, Language::Spanish)[2], "Español (de un archivo)");
    }
}
