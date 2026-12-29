//! The list of the songs of a music window, in the order in which they play. Design: `music-player-queue`.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, UniformListScrollHandle, WeakEntity,
    Window, div, px, uniform_list,
};
use leview_core::ipc::SongInfo;

use super::music::{MusicView, song_name};
use crate::i18n::t;
use crate::opening::SongSource;
use crate::player::bar::is_narrow;
use crate::player::time;
use crate::ui::button::IconButton;
use crate::ui::focus::{CONTROL, focus_ring};
use crate::ui::icon::{Icon, icon};
use crate::ui::tokens::{CAPTION, STRONG, StyledText, Theme, radius, size as sizes, space};

const HEADER: f32 = 44.0;
const ROW: f32 = 36.0;
/// The place of a song, or the mark of the one that plays.
const FIRST_CELL: f32 = 20.0;
const MARK: f32 = 18.0;

pub enum QueueEvent {
    /// The user wants the song of this place.
    Picked(usize),
    Closed,
}

impl EventEmitter<QueueEvent> for QueuePanel {}

pub struct QueuePanel {
    music: WeakEntity<MusicView>,
    tags: Rc<dyn SongSource>,
    /// The tags that have been read.
    known: HashMap<PathBuf, SongInfo>,
    /// Those of the rows on screen that are being read. A row that goes away does not need them any more.
    asked: HashMap<PathBuf, Task<()>>,
    scroll: UniformListScrollHandle,
    /// The row that the keyboard is on. The list is one stop of Tab, and the arrows move inside it.
    cursor: usize,
    focus: FocusHandle,
    _music: Subscription,
}

impl QueuePanel {
    pub fn new(
        music: &gpui::Entity<MusicView>,
        tags: Rc<dyn SongSource>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            music: music.downgrade(),
            tags,
            known: HashMap::new(),
            asked: HashMap::new(),
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            focus: cx.focus_handle().tab_stop(true),
            _music: cx.observe(music, |_, _, cx| cx.notify()),
        }
    }

    /// Shows the row of a place, which is that of the song that plays.
    pub fn show(&mut self, place: usize, cx: &mut Context<Self>) {
        self.cursor = place;
        self.scroll.scroll_to_item(place, ScrollStrategy::Center);
        cx.notify();
    }

    /// What is known of a song.
    pub fn info(&self, path: &Path) -> Option<&SongInfo> {
        self.known.get(path)
    }

    /// The file of a song is another one now.
    pub fn forget(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.known.remove(path);
        self.asked.remove(path);
        cx.notify();
    }

    /// Asks for the tags of the songs of these rows, and forgets the other requests.
    fn read_tags(&mut self, songs: &[PathBuf], cx: &mut Context<Self>) {
        self.asked.retain(|path, _| songs.contains(path));
        for path in songs {
            if self.known.contains_key(path) || self.asked.contains_key(path) {
                continue;
            }
            let song = self.tags.song(path.clone(), None);
            let of = path.clone();
            let reading = cx.spawn(async move |this, cx| {
                // A song without tags has its name, and so does one that cannot be read.
                let info = match song.await {
                    Ok(Ok(song)) => song.info,
                    _ => SongInfo::default(),
                };
                let _ = this.update(cx, |this, cx| {
                    this.asked.remove(&of);
                    this.known.insert(of, info);
                    cx.notify();
                });
            });
            self.asked.insert(path.clone(), reading);
        }
    }

    fn press_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(music) = self.music.upgrade() else {
            return;
        };
        let last = music.read(cx).queue().len() - 1;
        let to = match event.keystroke.key.as_str() {
            "up" => self.cursor.saturating_sub(1),
            "down" => (self.cursor + 1).min(last),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        cx.stop_propagation();
        self.cursor = to;
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<impl IntoElement + use<>> {
        let Some(music) = self.music.upgrade() else {
            return Vec::new();
        };
        let music = music.read(cx);
        let queue = music.queue();
        let songs: Vec<_> = range
            .clone()
            .filter_map(|place| {
                Some(Row {
                    place,
                    path: queue.song(place)?.to_owned(),
                    count: queue.len(),
                    is_current: place == queue.place(),
                    is_failed: queue.is_failed(place),
                    duration_ms: None,
                    name: SharedString::default(),
                })
            })
            .collect();
        let playing = music.duration_ms(cx);
        // The list also asks for its first row apart, to measure it.
        let is_measuring = range == (0..1) && queue.len() > 1;
        if !is_measuring {
            let paths: Vec<_> = songs.iter().map(|row| row.path.clone()).collect();
            self.read_tags(&paths, cx);
            if !range.is_empty() {
                self.cursor = self.cursor.clamp(range.start, range.end - 1);
            }
        }
        songs
            .into_iter()
            .map(|mut row| {
                let info = self.known.get(&row.path);
                row.name = info
                    .and_then(|info| info.title.clone())
                    .map_or_else(|| song_name(&row.path), SharedString::from);
                row.duration_ms = info.and_then(|info| info.duration_ms);
                if row.is_current && playing.is_some() {
                    row.duration_ms = playing;
                }
                self.row(row, window, cx)
            })
            .collect()
    }

    fn row(
        &self,
        row: Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = Theme::of(cx);
        let colours = theme.colours;
        let Row { place, .. } = row;
        let id = SharedString::from(format!("song-{}", place + 1));
        let duration = row.duration_ms.map(|ms| {
            let total = time::total(ms);
            time::clock(total, total)
        });
        let state = if row.is_failed {
            Some("queue-failed")
        } else {
            row.is_current.then_some("queue-current")
        };
        let has_cursor = place == self.cursor;
        let mark = if row.is_current {
            icon(Icon::Volume, MARK, colours.text).into_any_element()
        } else {
            (place + 1).to_string().into_any_element()
        };
        let end = if row.is_failed {
            Some(div().text(CAPTION).child(t(cx, "queue-failed")))
        } else {
            duration.clone().map(|time| div().tabular().child(time))
        };
        div()
            .id(id.clone())
            .debug_selector({
                let id = id.to_string();
                || id
            })
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(row.name.clone())
            .when_some(duration, |row, time| row.aria_value(time))
            .when_some(state, |row, state| row.aria_description(t(cx, state)))
            .aria_position_in_set(place + 1)
            .aria_size_of_set(row.count)
            .when(has_cursor, |row| row.track_focus(&self.focus))
            .key_context(CONTROL)
            .relative()
            .flex()
            .items_center()
            .gap(px(space::S8))
            .w_full()
            .h(px(ROW))
            .px(px(space::S8))
            .rounded(px(radius::CONTROL))
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .active(|style| style.bg(colours.pressed))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.cursor = place;
                cx.emit(QueueEvent::Picked(place));
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .min_w(px(FIRST_CELL))
                    .tabular()
                    .text_color(colours.text_2)
                    .child(mark),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(row.is_current, |name| name.text(STRONG))
                    .when(row.is_failed, |name| {
                        name.text_color(colours.text_2).line_through()
                    })
                    .child(row.name),
            )
            .children(end.map(|end| end.flex_none().text_color(colours.text_2)))
            .when(row.is_current, |row| {
                row.bg(colours.hover).child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(space::S2))
                        .rounded_b(px(radius::CONTROL))
                        .bg(theme.accent.ui),
                )
            })
            .children(
                has_cursor
                    // Inside, because the rows touch each other.
                    .then(|| focus_ring(&self.focus, 0.0, radius::CONTROL, window, cx))
                    .flatten(),
            )
    }
}

struct Row {
    place: usize,
    path: PathBuf,
    count: usize,
    is_current: bool,
    is_failed: bool,
    name: SharedString,
    duration_ms: Option<u64>,
}

impl Render for QueuePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let count = self
            .music
            .upgrade()
            .map_or(0, |music| music.read(cx).queue().len());
        let title = t(cx, "queue-title");
        div()
            .id("queue")
            .debug_selector(|| "queue".to_owned())
            .role(Role::Complementary)
            .accessibility_id("queue")
            .aria_label(title.clone())
            // Clicks on it are not for what is behind it in a narrow window.
            .occlude()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(sizes::SIDE_PANEL))
            .h_full()
            .bg(colours.surface)
            .border_l_1()
            .border_color(colours.line)
            .when(is_narrow(window), |panel| {
                panel.absolute().top_0().right_0().bottom_0().max_w_full()
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(HEADER))
                    .pl(px(space::S16))
                    .pr(px(space::S4))
                    .child(
                        div()
                            .id("queue-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(title.clone())
                            .text(STRONG)
                            .child(title),
                    )
                    .child(
                        IconButton::new("queue-close", Icon::Close, t(cx, "queue-close"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(QueueEvent::Closed))),
                    ),
            )
            .child(
                div()
                    .id("queue-songs")
                    .role(Role::List)
                    .aria_label(t(cx, "queue-title"))
                    .on_key_down(cx.listener(|this, event, _, cx| this.press_key(event, cx)))
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list("queue-rows", count, cx.processor(Self::rows))
                            .track_scroll(&self.scroll)
                            .size_full()
                            .pt(px(space::S4))
                            .pb(px(space::S16))
                            .px(px(space::S8)),
                    ),
            )
    }
}

/// Whether the keyboard is somewhere in the panel.
pub fn has_focus(panel: &gpui::Entity<QueuePanel>, window: &Window, cx: &App) -> bool {
    panel.read(cx).focus.is_focused(window)
}
