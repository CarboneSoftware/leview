//! The editor of a video: it keeps a part of it, turns it and takes its sound away (FR-29, FR-30). It covers the whole
//! window, and what plays goes on being that of the player. Design: `video-editor-*`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, canvas, div, px, rgb,
};
use leview_core::edit::History;
use leview_core::export_plan::{Contents, Cut, ExportPlan, Notice, VideoEdit, plan_export};
use leview_core::ipc::TrackKind;
use leview_core::{Error, ErrorKind, trace};
use leview_win::file::FileId;

use super::panel::{caption, column, heading, wide};
use super::save_dialog::{SaveTools, hint};
use super::strip::{Grip, Strip};
use super::{Acts, PANEL, Redo, Undo, bar_of};
use crate::i18n::{t, t_with, t_with_all};
use crate::info::source::{Languages, languages};
use crate::numbers::mark;
use crate::opening::received;
use crate::player::bar::{Bar, is_narrow};
use crate::player::playback::{Playback, PlaybackEvent};
use crate::player::{BLACK, LeaveFullScreen, time, with_keys};
use crate::ui::button::{Button, IconButton};
use crate::ui::choice::Segments;
use crate::ui::frame::TitleBar;
use crate::ui::icon::Icon;
use crate::ui::notice::notices;
use crate::ui::scroll::scrolled;
use crate::ui::slider::Move;
use crate::ui::switch::Switch;
use crate::ui::tokens::{BODY, STRONG, StyledText, Theme, radius, space};
use crate::windows::file_notice::FileNotice;
use crate::windows::media::SaveAs;

/// The key context of this editor, besides that of a player.
pub(super) const VIDEO_EDITOR: &str = "VideoEditor";
/// In a narrower window, the times of the part that is kept go without their name.
const NAMELESS: f32 = 900.0;
const TIME_WIDTH: f32 = 56.0;
/// How long a start has not moved when it is looked for the key picture before it.
const REST: Duration = Duration::from_millis(150);

pub enum VideoEvent {
    /// The user wants to go back to the player.
    Leave,
    /// The user wants to save what was done. `is_late` if it was asked before and it has had to wait.
    Save { is_late: bool },
    /// Nobody can know what there is in the file.
    Failed(Error),
}

impl EventEmitter<VideoEvent> for VideoEditor {}

/// What is changed little by little, and is one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Start,
    End,
}

/// The file, as it was when it began to be edited.
#[derive(Clone)]
struct Known {
    contents: Arc<Contents>,
    /// The names of those of its tracks.
    languages: Languages,
    file: FileId,
}

/// Where the last key picture at or before a start is.
struct Key {
    start_ms: u64,
    us: Result<u64, Error>,
}

/// How a video is saved with what was done to it.
pub struct Work {
    pub plan: ExportPlan,
    pub edit: VideoEdit,
    pub file: FileId,
    pub languages: Languages,
}

pub struct VideoEditor {
    focus: FocusHandle,
    path: PathBuf,
    name: SharedString,
    playback: Entity<Playback>,
    notice: Entity<FileNotice>,
    history: History<VideoEdit, Part>,
    known: Option<Known>,
    key: Option<Key>,
    keying: Option<Task<()>>,
    /// The user wants to save as soon as it is known where the copy starts.
    is_saving_soon: bool,
    /// Only the part that is kept plays.
    is_playing_part: bool,
    /// In a narrow window, the options are over the picture while the user wants.
    is_panel_open: bool,
    _knowing: Task<()>,
    _events: Subscription,
}

impl VideoEditor {
    /// `playback` is that of the player, which has the video open and knows its length, `length_ms`.
    pub fn new(
        path: PathBuf,
        name: SharedString,
        length_ms: u64,
        playback: Entity<Playback>,
        notice: Entity<FileNotice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let events = cx.subscribe_in(&playback, window, |this, _, event, _, cx| {
            this.hear(event, cx);
        });
        // Until the user says so.
        playback.update(cx, |playback, cx| {
            if playback.is_playing() {
                playback.play_or_pause(cx);
            }
            playback.leave_room(0);
        });
        let saver = cx.global::<SaveTools>().0.clone();
        let (contents, file) = (saver.contents(path.clone()), saver.look(path.clone()));
        let knowing = cx.spawn(async move |this, cx| {
            let known = async {
                let contents = Arc::new(received(contents.await)?);
                let gone = || Error::new(ErrorKind::NotFound, "it is no longer there");
                let file = received(file.await)?.ok_or_else(gone)?;
                let of = contents.clone();
                let names = cx.background_spawn(async move {
                    let codes = of
                        .streams
                        .iter()
                        .filter_map(|stream| stream.language.as_ref());
                    languages(codes)
                });
                Ok(Known {
                    contents,
                    languages: names.await,
                    file,
                })
            };
            let known: Result<Known, Error> = known.await;
            let _ = this.update(cx, |this, cx| {
                match known {
                    Ok(known) => this.known = Some(known),
                    Err(error) => {
                        trace::failure("contents_failed", &error);
                        cx.emit(VideoEvent::Failed(error));
                    }
                }
                this.follow_start(cx);
                if this.plan().is_some() && std::mem::take(&mut this.is_saving_soon) {
                    cx.emit(VideoEvent::Save { is_late: true });
                }
                cx.notify();
            });
        });
        Self {
            focus: cx.focus_handle(),
            path,
            name,
            playback,
            notice,
            history: History::new(VideoEdit::new(length_ms)),
            known: None,
            key: None,
            keying: None,
            is_saving_soon: false,
            is_playing_part: false,
            is_panel_open: false,
            _knowing: knowing,
            _events: events,
        }
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn edit(&self) -> &VideoEdit {
        self.history.now()
    }

    /// Whether what would be saved is not the file as it is.
    pub fn is_edited(&self) -> bool {
        let edit = self.edit();
        edit.is_trimmed() || edit.rotation() != 0 || edit.mute
    }

    pub fn can_save(&self) -> bool {
        self.is_edited() && self.known.is_some()
    }

    /// The player is as it was before this.
    pub fn end(&self, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, _| playback.show_edit(0, false));
    }

    /// Where the key picture is, if it is known. At the beginning there is always one.
    fn key_us(&self) -> Option<Result<u64, Error>> {
        let start_ms = self.edit().start_ms();
        if start_ms == 0 {
            return Some(Ok(0));
        }
        let key = self.key.as_ref().filter(|key| key.start_ms == start_ms)?;
        Some(key.us.clone())
    }

    /// How it would be saved now. Nothing until all that it needs is known.
    fn plan(&self) -> Option<Result<ExportPlan, Error>> {
        let known = self.known.as_ref()?;
        let key_us = self.key_us()?;
        Some(key_us.and_then(|key_us| plan_export(&known.contents, self.edit(), key_us)))
    }

    /// What has to be saved. Nothing if it is not known yet what the file has or where the copy starts: it says it when it is.
    pub fn work(&mut self, cx: &mut Context<Self>) -> Option<Result<Work, Error>> {
        let Some((known, plan)) = self.known.clone().zip(self.plan()) else {
            self.is_saving_soon = true;
            cx.notify();
            return None;
        };
        if plan.is_err() {
            // The next time it is looked for again.
            self.key = None;
            self.follow_start(cx);
        }
        let edit = *self.edit();
        Some(plan.map(|plan| Work {
            plan,
            edit,
            file: known.file,
            languages: known.languages,
        }))
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.can_save() {
            cx.emit(VideoEvent::Save { is_late: false });
        }
    }

    /// Does something to the edit. It is the same step as the last one while `part` is.
    fn act(
        &mut self,
        part: Option<Part>,
        act: impl FnOnce(&mut VideoEdit),
        cx: &mut Context<Self>,
    ) {
        let mut edit = *self.edit();
        act(&mut edit);
        if self.history.change(edit, part) {
            self.changed(cx);
        }
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.history.undo() {
            self.changed(cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if self.history.redo() {
            self.changed(cx);
        }
    }

    /// The player shows what would be saved.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.is_saving_soon = false;
        let (degrees, is_silent) = (self.edit().rotation(), self.edit().mute);
        self.playback
            .update(cx, |playback, _| playback.show_edit(degrees, is_silent));
        self.follow_start(cx);
        cx.notify();
    }

    /// Looks for the key picture of the start, once it has stopped moving.
    fn follow_start(&mut self, cx: &mut Context<Self>) {
        let start_ms = self.edit().start_ms();
        let (None, Some(known)) = (self.key_us(), self.known.clone()) else {
            return;
        };
        let saver = cx.global::<SaveTools>().0.clone();
        let path = self.path.clone();
        // The one before it, if there is one, is of no more use.
        self.keying = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let us = received(
                saver
                    .key_before(path, known.contents, start_ms * 1000)
                    .await,
            );
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = &us {
                    trace::failure("key_failed", error);
                }
                this.key = Some(Key { start_ms, us });
                if std::mem::take(&mut this.is_saving_soon) {
                    cx.emit(VideoEvent::Save { is_late: true });
                }
                cx.notify();
            });
        }));
    }

    /// Where playback is.
    fn at_ms(&self, cx: &App) -> u64 {
        let playback = self.playback.read(cx);
        let length = self.edit().length_ms();
        if playback.state().ended {
            length
        } else {
            playback.position_ms().min(length)
        }
    }

    fn hear(&mut self, event: &PlaybackEvent, cx: &mut Context<Self>) {
        if self.is_playing_part {
            let (start, end) = (self.edit().start_ms(), self.edit().end_ms());
            let playback = self.playback.read(cx);
            let (is_playing, at) = (playback.is_playing(), playback.position_ms());
            if !is_playing {
                self.is_playing_part = false;
            } else if matches!(event, PlaybackEvent::Moved { .. }) && at >= end {
                self.is_playing_part = false;
                self.playback.update(cx, |playback, cx| {
                    playback.play_or_pause(cx);
                    playback.jump(end, true, cx);
                });
            } else if matches!(event, PlaybackEvent::Used) && !(start..end).contains(&at) {
                // The user has gone somewhere else.
                self.is_playing_part = false;
            }
        }
        cx.notify();
    }

    /// Plays the part that is kept from its start to its end, or stops.
    fn play_part(&mut self, cx: &mut Context<Self>) {
        let start = self.edit().start_ms();
        let is_stopping = self.is_playing_part;
        self.playback.update(cx, |playback, cx| {
            if !is_stopping {
                playback.jump(start, true, cx);
            }
            if playback.is_playing() == is_stopping {
                playback.play_or_pause(cx);
            }
        });
        self.is_playing_part = !is_stopping;
        cx.notify();
    }

    /// The picture follows what the user moves, so that it is seen where it will be cut.
    fn moved(&mut self, grip: Grip, ms: u64, moved: Move, cx: &mut Context<Self>) {
        let at = match grip {
            Grip::Position => ms,
            Grip::Start => {
                self.act(Some(Part::Start), |edit| edit.set_start(ms), cx);
                self.edit().start_ms()
            }
            Grip::End => {
                self.act(Some(Part::End), |edit| edit.set_end(ms), cx);
                self.edit().end_ms()
            }
        };
        let is_exact = moved == Move::Done;
        self.playback.update(cx, |playback, cx| {
            let had_ended = playback.state().ended;
            playback.jump(at, is_exact, cx);
            // From its end it would go on playing.
            if had_ended && playback.is_playing() {
                playback.play_or_pause(cx);
            }
        });
    }

    fn start_here(&mut self, cx: &mut Context<Self>) {
        let at = self.at_ms(cx);
        self.act(None, |edit| edit.set_start(at), cx);
    }

    fn end_here(&mut self, cx: &mut Context<Self>) {
        let at = self.at_ms(cx);
        self.act(None, |edit| edit.set_end(at), cx);
    }

    fn time(&self, ms: u64, cx: &App) -> SharedString {
        time::precise(ms, self.edit().length_ms(), &mark(cx)).into()
    }

    /// What a control does. The pointer does not leave the focus on it.
    fn press<F: Fn(&mut Self, &mut Context<Self>) + 'static>(
        cx: &mut Context<Self>,
        act: F,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<F> {
        let this = cx.weak_entity();
        move |event, window, cx| {
            let _ = this.update(cx, |this, cx| {
                if !event.is_keyboard() {
                    window.focus(&this.focus, cx);
                }
                act(this, cx);
            });
        }
    }

    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> TitleBar {
        let is_narrow = is_narrow(window);
        let panel = is_narrow.then(|| {
            IconButton::new("edit-panel-open", Icon::Adjust, t(cx, "trim-options"))
                .toggled(self.is_panel_open)
                .on_click(Self::press(cx, |this, cx| {
                    this.is_panel_open = !this.is_panel_open;
                    cx.notify();
                }))
                .into_any_element()
        });
        let acts = Acts {
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            can_save: self.can_save(),
            // Without room for both, the button is enough.
            has_line: !is_narrow,
            extra: panel,
            undo: Box::new(Self::press(cx, Self::undo)),
            redo: Box::new(Self::press(cx, Self::redo)),
            leave: Box::new(Self::press(cx, |_, cx| cx.emit(VideoEvent::Leave))),
            save: Box::new(Self::press(cx, Self::save)),
        };
        let bar = bar_of(self.name.clone(), acts, window, cx);
        if self.is_edited() && !is_narrow {
            bar.note(t(cx, "edit-unsaved"))
        } else {
            bar
        }
    }

    fn cut_options(&self, cx: &mut Context<Self>) -> Div {
        let text_2 = Theme::of(cx).colours.text_2;
        let help = |key, cx: &App| div().text_color(text_2).child(t(cx, key));
        if !self.edit().is_trimmed() {
            return column(space::S8).child(help("trim-help", cx));
        }
        let cut = self.edit().cut;
        let label = t(cx, "trim-cut");
        let this = cx.weak_entity();
        let options = vec![
            ("trim-quick", t(cx, "trim-quick")),
            ("trim-exact", t(cx, "trim-exact")),
        ];
        let segments = Segments::new(
            "trim-cut",
            label.clone(),
            options,
            usize::from(cut == Cut::Exact),
            move |place, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if !window.last_input_was_keyboard() {
                        window.focus(&this.focus, cx);
                    }
                    let cut = if place == 0 { Cut::Quick } else { Cut::Exact };
                    this.act(None, |edit| edit.cut = cut, cx);
                });
            },
        );
        let about = match cut {
            Cut::Quick => "trim-quick-help",
            Cut::Exact => "trim-exact-help",
        };
        let earlier = self.plan().and_then(Result::ok).and_then(|plan| {
            plan.notices.iter().find_map(|notice| match notice {
                Notice::StartsEarlier { at_ms, .. } => Some(*at_ms),
                _ => None,
            })
        });
        let earlier = earlier.map(|at_ms| {
            let text = t_with(cx, "trim-earlier", "time", self.time(at_ms, cx).to_string());
            hint("trim-earlier", Icon::Info, text, cx)
        });
        column(space::S8)
            .child(caption(label, cx))
            .child(segments)
            .child(help(about, cx))
            .children(earlier)
    }

    fn turn_options(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id, icon, label, quarters: i8, cx: &mut Context<Self>| {
            let press = Self::press(cx, move |this, cx| {
                this.act(None, |edit| edit.turn(quarters), cx);
            });
            wide(Button::new(id, t(cx, label)).icon(icon).on_click(press))
        };
        let left = button("turn-left", Icon::RotateLeft, "edit-left", -1, cx);
        let right = button("turn-right", Icon::RotateRight, "edit-right", 1, cx);
        let label = t(cx, "edit-turn");
        let is_slow = self
            .known
            .as_ref()
            .is_some_and(|known| known.contents.turning_compresses());
        let slow = is_slow.then(|| {
            let text = t(cx, "trim-turn-slow");
            hint("trim-turn-slow", Icon::Info, text, cx)
        });
        column(space::S8)
            .id("edit-turn")
            .role(Role::Group)
            .aria_label(label.clone())
            .child(caption(label, cx))
            .child(div().flex().gap(px(space::S8)).child(left).child(right))
            .children(slow)
    }

    fn sound_option(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // While its file is let go of, the player knows no tracks.
        let has_sound = match &self.known {
            Some(known) => known.contents.has_sound(),
            None => {
                let playback = self.playback.read(cx);
                playback.tracks(TrackKind::Audio).next().is_some()
            }
        };
        let label = t(cx, "trim-mute");
        let this = cx.weak_entity();
        has_sound.then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S8))
                .child(div().min_w_0().child(label.clone()))
                .child(Switch::new(
                    "trim-mute",
                    label,
                    self.edit().mute,
                    move |mute, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if !window.last_input_was_keyboard() {
                                window.focus(&this.focus, cx);
                            }
                            this.act(None, |edit| edit.mute = mute, cx);
                        });
                    },
                ))
        })
    }

    fn panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_narrow = is_narrow(window);
        if is_narrow && !self.is_panel_open {
            return None;
        }
        let title = t(cx, "trim-title");
        let options = column(space::S24)
            .child(self.cut_options(cx))
            .child(self.turn_options(cx))
            .children(self.sound_option(cx));
        let body = scrolled("edit-options", None, false, window, cx, |body| {
            body.flex_1()
                .flex()
                .flex_col()
                .pt(px(space::S4))
                .px(px(space::S16))
                .pb(px(space::S16))
                .child(options)
        });
        let colours = Theme::of(cx).colours;
        let panel = div()
            .id("edit-panel")
            .debug_selector(|| "edit-panel".to_owned())
            .role(Role::Group)
            .aria_label(title.clone())
            .occlude()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(PANEL))
            .bg(colours.surface)
            .border_l_1()
            .border_color(colours.line)
            .when(is_narrow, |panel| {
                // The picture goes on being as large as it was.
                panel.absolute().top_0().right_0().bottom_0()
            })
            .child(heading(title))
            .child(body);
        Some(panel.into_any_element())
    }

    /// Where the player draws the video, under everything else.
    fn stage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shows_picture = self.playback.read(cx).has_picture();
        let playback = self.playback.clone();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // Over the video there is nothing, so that it is seen.
            .when(!shows_picture, |stage| stage.bg(rgb(BLACK)))
            .child(
                div()
                    .id("video")
                    .debug_selector(|| "video".to_owned())
                    .role(Role::Video)
                    .accessibility_id("video")
                    .aria_label(self.name.clone())
                    .absolute()
                    .inset_0(),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let covered = playback.update(cx, |playback, _| {
                            playback
                                .surface()
                                .map_or(Ok(()), |surface| surface.cover(bounds, window))
                        });
                        if let Err(error) = covered {
                            trace::failure("surface_failed", &error);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                notices()
                    .children(self.is_saving_soon.then(|| preparing(cx)))
                    .child(self.notice.clone()),
            )
    }

    /// What is kept, and how long it is.
    fn selection(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let edit = self.edit();
        let [start, end, length] =
            [edit.start_ms(), edit.end_ms(), edit.selected_ms()].map(|ms| self.time(ms, cx));
        let range = format!("{start} – {end}");
        let whole = t_with_all(
            cx,
            "trim-selected-text",
            [
                ("start", start.to_string()),
                ("end", end.to_string()),
                ("length", length.to_string()),
            ],
        );
        let is_named = window.viewport_size().width >= px(NAMELESS);
        div()
            .id("trim-selected")
            .debug_selector(|| "trim-selected".to_owned())
            .role(Role::Status)
            .accessibility_id("trim-selected")
            .aria_label(whole)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S8))
            .mr(px(space::S8))
            .tabular()
            .whitespace_nowrap()
            .when(is_named, |selected| {
                let name = div().text_color(Theme::of(cx).colours.text_2);
                selected.child(name.child(t(cx, "trim-selected")))
            })
            .child(range)
            .child(div().text(STRONG).child(length))
    }

    fn strip(&self, cx: &mut Context<Self>) -> Strip {
        let edit = self.edit();
        let moments = [edit.start_ms(), edit.end_ms(), self.at_ms(cx)];
        let (this, moving) = (cx.weak_entity(), cx.weak_entity());
        Strip::new(
            edit.length_ms(),
            moments.map(|ms| (ms, self.time(ms, cx))),
            move |_, cx| {
                let _ = this.update(cx, |this, _| this.history.settle());
            },
            move |grip, ms, moved, window, cx| {
                let _ = moving.update(cx, |this, cx| {
                    if !window.last_input_was_keyboard() {
                        window.focus(&this.focus, cx);
                    }
                    this.moved(grip, ms, moved, cx);
                });
            },
        )
    }

    fn bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_narrow = is_narrow(window);
        let (is_ready, at) = (self.playback.read(cx).is_ready(), self.at_ms(cx));
        let bar = Bar {
            playback: self.playback.clone(),
            focus: self.focus.clone(),
            hidden: false,
        };
        let label = if self.is_playing_part {
            "trim-playing"
        } else {
            "trim-play"
        };
        let play = Button::new("trim-play", t(cx, label))
            .disabled(!is_ready || !self.edit().is_trimmed())
            .on_click(Self::press(cx, Self::play_part));
        let here = |id, icon, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>| {
            Button::new(id, t(cx, id))
                .icon(icon)
                .compact(is_narrow)
                .disabled(!is_ready)
                .on_click(Self::press(cx, act))
        };
        let shown = self.time(at, cx);
        let position = div()
            .id("trim-now")
            .debug_selector(|| "trim-now".to_owned())
            .role(Role::Label)
            .accessibility_id("trim-now")
            // AccessKit names a label by its value.
            .aria_value(format!("{}: {shown}", t(cx, "trim-position")))
            .flex_none()
            .mx(px(space::S8))
            .min_w(px(TIME_WIDTH))
            .tabular()
            .child(shown);
        let ends = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(space::S4))
            .ml_auto()
            .child(self.selection(window, cx))
            .child(here(
                "trim-start-here",
                Icon::SetStart,
                Self::start_here,
                cx,
            ))
            .child(here("trim-end-here", Icon::SetEnd, Self::end_here, cx));
        div()
            .debug_selector(|| "trim-bar".to_owned())
            .occlude()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(space::S12))
            .pt(px(space::S16))
            .px(px(space::S16))
            .pb(px(space::S12))
            .bg(Theme::of(cx).colours.surface)
            .child(self.strip(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::S4))
                    .child(bar.play(cx))
                    .child(position)
                    .child(play)
                    .child(ends),
            )
    }
}

/// To look for the start of the copy in a large video can take long.
fn preparing(cx: &App) -> impl IntoElement + use<> {
    let Theme { colours, .. } = Theme::of(cx);
    let text = t(cx, "trim-preparing");
    div()
        .id("trim-preparing")
        .debug_selector(|| "trim-preparing".to_owned())
        .role(Role::Status)
        .accessibility_id("trim-preparing")
        .aria_label(text.clone())
        .occlude()
        .px(px(space::S12))
        .py(px(space::S8))
        .bg(colours.raised)
        .border_1()
        .border_color(colours.line)
        .rounded(px(radius::PANEL))
        .shadow(Theme::of(cx).shadow())
        .child(text)
}

impl Render for VideoEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let work = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.stage(cx))
            .children(self.panel(window, cx));
        let view = div()
            .flex()
            .flex_col()
            .size_full()
            .track_focus(&self.focus)
            .text(BODY)
            .text_color(colours.text)
            // The window is transparent where the video is.
            .child(
                div()
                    .flex_none()
                    .bg(colours.surface)
                    .child(self.title_bar(window, cx)),
            )
            .child(work)
            .child(self.bar(window, cx));
        div()
            .size_full()
            .key_context(VIDEO_EDITOR)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &SaveAs, _, cx| this.save(cx)))
            .on_action(cx.listener(|this, _: &LeaveFullScreen, _, cx| {
                this.is_panel_open = false;
                this.is_saving_soon = false;
                cx.notify();
            }))
            .child(with_keys(view, &self.playback))
    }
}
