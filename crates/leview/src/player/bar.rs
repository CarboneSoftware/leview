//! The controls that every player has in its bar.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use leview_core::settings::TimeDisplay;

use super::playback::{JUMP_MS, Playback, VOLUME_STEP};
use super::time;
use super::tracks::unusual_speed;
use crate::i18n::t;
use crate::preferences::Preferences;
use crate::ui::bar_menu::{BarMenu, Face};
use crate::ui::button::IconButton;
use crate::ui::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use crate::ui::icon::Icon;
use crate::ui::slider::{self, Move, Slider, pending_rail};
use crate::ui::tokens::{StyledText, Theme, radius, size as sizes, space};
use crate::ui::tooltip::Tooltip;

/// Where the timeline is in the bar, and how far above the bar its label ends.
const TIMELINE_TOP: f32 = 2.0;
const LABEL_GAP: f32 = space::S8;
const VOLUME_WIDTH: f32 = 80.0;
/// In a narrower window, the volume has only its button.
const NARROW: f32 = 640.0;
/// In a narrower one, the times of a file of hours and the value of the speed do not fit together.
const TIGHT: f32 = 480.0;
const TIME_HEIGHT: f32 = 28.0;

/// Whether the window is so narrow that some things of a player change their place.
pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width < px(NARROW)
}

/// What a bar shows and how.
#[derive(Clone)]
pub struct Bar {
    pub playback: Entity<Playback>,
    /// The focus of the view.
    pub focus: FocusHandle,
    /// The view hides its controls for now.
    pub hidden: bool,
}

impl Bar {
    /// What a control does when it is pressed. The pointer does not leave the focus on it, so that the keys go on
    /// being those of the view.
    pub fn press(
        &self,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let focus = self.focus.clone();
        move |event, window, cx| {
            if !event.is_keyboard() {
                window.focus(&focus, cx);
            }
            act(window, cx);
        }
    }

    /// The bar with its timeline and nothing else.
    pub fn empty(&self, cx: &mut App) -> Div {
        div()
            .debug_selector(|| "player-bar".to_owned())
            // Clicks on it are not for what is behind it.
            .occlude()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .h(px(sizes::BAR_PLAYER))
            .pt(px(slider::HEIGHT))
            .px(px(space::S12))
            .bg(Theme::of(cx).colours.surface)
            .child(
                div()
                    .absolute()
                    .top(px(TIMELINE_TOP))
                    .left(px(space::S16))
                    .right(px(space::S16))
                    .children(self.timeline(cx)),
            )
    }

    pub fn play(&self, cx: &mut App) -> IconButton {
        let playback = self.playback.read(cx);
        let state = playback.state();
        let (icon, label) = if state.ended {
            (Icon::Again, "player-play-again")
        } else if state.paused || !playback.is_open() {
            (Icon::Play, "player-play")
        } else {
            (Icon::Pause, "player-pause")
        };
        let ready = playback.is_ready();
        let playback = self.playback.clone();
        IconButton::new("play", icon, t(cx, label))
            .main()
            .unseen(self.hidden)
            .shortcut(t(cx, "shortcut-play"))
            .disabled(!ready)
            .on_click(self.press(move |_, cx| playback.update(cx, Playback::play_or_pause)))
    }

    /// The button of the previous file, if `steps` is -1, or of the next one, if it is 1.
    pub fn browse(
        &self,
        steps: isize,
        can_go: bool,
        act: impl Fn(&mut Window, &mut App) + 'static,
        cx: &App,
    ) -> IconButton {
        let (id, icon, label, keys) = if steps < 0 {
            (
                "previous",
                Icon::PreviousTrack,
                "media-previous",
                "shortcut-page-up",
            )
        } else {
            ("next", Icon::NextTrack, "media-next", "shortcut-page-down")
        };
        IconButton::new(id, icon, t(cx, label))
            .unseen(self.hidden)
            .shortcut(t(cx, keys))
            .disabled(!can_go)
            .on_click(self.press(act))
    }

    fn timeline(&self, cx: &mut App) -> Option<AnyElement> {
        let playback = self.playback.read(cx);
        if !playback.is_ready() {
            let opening = !playback.state().paused;
            return Some(pending_rail(opening, cx).into_any_element());
        }
        let duration = playback.duration_ms()?;
        let total = time::total(duration);
        let position = if playback.state().ended {
            duration
        } else {
            playback.position_ms()
        };
        let over = playback.preview(cx);
        let playback = self.playback.downgrade();
        let looked = playback.clone();
        let timeline = Slider::new(
            "timeline",
            t(cx, "player-position"),
            [position, duration, JUMP_MS].map(|ms| ms as f64 / 1000.0),
            time::clock(time::elapsed(position, total), total).into(),
            move |seconds, moved, _, cx| {
                let ms = (seconds * 1000.0).round() as u64;
                let _ = playback.update(cx, |playback, cx| {
                    playback.jump(ms, moved == Move::Done, cx);
                });
            },
        )
        .over(over)
        .shortcut(t(cx, "shortcut-position"))
        .unseen(self.hidden)
        .on_hover(move |seconds, window, cx| {
            let _ = looked.update(cx, |playback, cx| match seconds {
                Some(seconds) => {
                    playback.look_at((seconds * 1000.0).round() as u64, window, cx);
                }
                None => playback.look_away(cx),
            });
        });
        // GPUI paints the label apart, so it would stay when the controls hide.
        let timeline = if self.hidden {
            timeline
        } else {
            timeline.hover(TIMELINE_TOP + LABEL_GAP, move |seconds| {
                time::clock((seconds as u64).min(total), total).into()
            })
        };
        Some(timeline.into_any_element())
    }

    /// The time that has passed, and the other one if the length is known. Nothing until the file is open.
    pub fn times(&self, window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
        let playback = self.playback.read(cx);
        if !playback.is_ready() {
            return None;
        }
        let total = playback.duration_ms().map(time::total);
        let known = total.unwrap_or(u64::MAX);
        let elapsed = if playback.state().ended && total.is_some() {
            known
        } else {
            time::elapsed(playback.position_ms(), known)
        };
        let shown = time::clock(elapsed, total.unwrap_or(elapsed));
        let label = t(cx, "player-elapsed");
        let is_tight =
            window.viewport_size().width < px(TIGHT) && unusual_speed(&self.playback, cx).is_some();
        let second = total.filter(|total| !is_tight || !time::has_hours(*total));
        let times = div()
            .flex()
            .flex_none()
            .items_center()
            .ml(px(space::S8))
            .tabular()
            .child(
                div()
                    .id("elapsed")
                    .debug_selector(|| "elapsed".to_owned())
                    .role(Role::Label)
                    .accessibility_id("elapsed")
                    // AccessKit names a label by its value.
                    .aria_value(format!("{label}: {shown}"))
                    .pr(px(space::S4))
                    .child(shown),
            )
            .children(second.map(|total| self.second_time(elapsed, total, window, cx)));
        Some(times)
    }

    /// What is left, or the total: a click changes from one to the other.
    fn second_time(
        &self,
        elapsed: u64,
        total: u64,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        const ID: &str = "second-time";
        const RING: f32 = space::S4;
        let colours = Theme::of(cx).colours;
        let (shown, label) = match Preferences::of(cx).time_display {
            TimeDisplay::Remaining => (time::remaining(elapsed, total), "player-remaining"),
            TimeDisplay::Total => (time::clock(total, total), "player-total"),
        };
        let label = t(cx, label);
        let focus = focus_handle(ID, TabOrder::Content, window, cx);
        div()
            .id(ID)
            .debug_selector(|| ID.to_owned())
            .role(Role::Button)
            .accessibility_id(ID)
            .aria_label(label.clone())
            .aria_value(shown.clone())
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TIME_HEIGHT))
            .px(px(space::S4))
            .rounded(px(radius::CONTROL))
            .text_color(colours.text_2)
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .active(|style| style.bg(colours.pressed))
            .when(!self.hidden, |time| {
                time.tooltip(Tooltip::builder(label, None))
            })
            .on_click(self.press(|_, cx| {
                Preferences::change(cx, |settings| {
                    settings.time_display = settings.time_display.other();
                });
                // The other players show the same one.
                cx.refresh_windows();
            }))
            .child(shown)
            .children(focus_ring(&focus, RING, radius::CONTROL + RING, window, cx))
    }

    /// The button that opens the menu `speeds`. In a narrow window the More menu has it, unless there is a value to show.
    pub fn speed(
        &self,
        speeds: &Entity<BarMenu>,
        window: &Window,
        cx: &mut App,
    ) -> Entity<BarMenu> {
        let text = unusual_speed(&self.playback, cx);
        let face = Face {
            absent: is_narrow(window) && text.is_none(),
            text,
            disabled: false,
            unseen: self.hidden,
        };
        speeds.update(cx, |speeds, _| speeds.set_face(face));
        speeds.clone()
    }

    pub fn volume(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let playback = self.playback.read(cx);
        let (icon, label) = if playback.sound().muted {
            (Icon::Mute, "player-unmute")
        } else {
            (Icon::Volume, "player-mute")
        };
        let volume = playback.audible();
        let playback = self.playback.clone();
        let to_change = self.playback.downgrade();
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(
                IconButton::new("mute", icon, t(cx, label))
                    .unseen(self.hidden)
                    .shortcut(t(cx, "shortcut-mute"))
                    .on_click(self.press(move |_, cx| playback.update(cx, Playback::mute))),
            )
            .when(!is_narrow(window), |group| {
                group.child(
                    div().w(px(VOLUME_WIDTH)).mr(px(space::S8)).child(
                        Slider::new(
                            "volume",
                            t(cx, "player-volume"),
                            [f64::from(volume), 100.0, f64::from(VOLUME_STEP)],
                            percentage(volume),
                            move |value, _, _, cx| {
                                let _ = to_change.update(cx, |playback, cx| {
                                    playback.set_volume(value.round() as u8, cx);
                                });
                            },
                        )
                        .shortcut(t(cx, "shortcut-volume"))
                        .unseen(self.hidden),
                    ),
                )
            })
    }
}

fn percentage(volume: u8) -> SharedString {
    format!("{volume} %").into()
}
