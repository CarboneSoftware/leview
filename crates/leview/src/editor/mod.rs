//! Changes to a file, and how they are saved. This is the editor of an image (FR-11): its tools, what is done with them and
//! the picture that they give. It covers the whole window. Design: `image-editor-*`.

mod audio;
pub mod canvas;
mod options;
mod panel;
pub mod save_dialog;
mod selection;
mod session;
mod stage;
mod strip;
#[cfg(test)]
mod tests;
mod text;
pub mod trim;
mod turns;
mod video;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext, Bounds, ClickEvent, Context, Entity,
    EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent,
    ModifiersChangedEvent, ParentElement, Pixels, Point, Render, RenderImage, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, actions, div, px,
};
use leview_core::edit::{EditDoc, Text};
use leview_core::ipc::ImageInfo;
use leview_core::picture::{Size, fitted};
use leview_core::viewport::{Drawing, Viewport, ZOOM_STEP};
use leview_core::{Error, ErrorKind, trace};
use leview_image::compose::{Part, Shown};
use leview_win::fonts::Layout;
use leview_win::locale::Regional;

use self::canvas::Canvas;
use self::options::Controls;
use self::save_dialog::{Edited, SaveTools};
use self::session::{Session, Tool};
use self::stage::Drag;
use self::text::Typing;
use self::turns::Turns;
use crate::i18n::{t, t_with, t_with_all};
use crate::opening::received;
use crate::player::bar::is_narrow;
use crate::ui::button::{Button, ButtonKind, IconButton};
use crate::ui::focus::{CONTROL, WRITING};
use crate::ui::frame::{self, TitleBar, WindowFrame};
use crate::ui::icon::Icon;
use crate::ui::menu::MenuButton;
use crate::ui::tokens::{StyledText, Theme, size as sizes, space};
use crate::viewer::image::{ImageSource, LOADING_DELAY, real_pixels, to_image};
use crate::windows::file_notice::{FileNotice, Said};
use crate::windows::media::{
    Next, PanDown, PanLeft, PanRight, PanUp, Previous, PrintFile, SaveAs, ZoomIn, ZoomOut,
};
use crate::windows::more::{edit_menu, separator};
use crate::workers::{self, Pending, Picture};

actions!(editor, [Undo, Redo, Accept]);

/// The key context of the editor.
const EDITOR: &str = "Editor";
/// The width of the panel with the options.
const PANEL: f32 = 288.0;
/// In a narrower window, the tools have only their icons.
const NAMELESS: f32 = 900.0;
const PERCENTAGE_WIDTH: f32 = 44.0;
/// The least that is left for the name of the file while the buttons of the title bar have words.
const NAME_ROOM: f32 = 72.0;
/// What the line between those buttons takes.
const LINE_ROOM: f32 = 1.0 + 3.0 * space::S4;
/// What is free around the whole picture, for the handles.
const MARGIN: f32 = space::S24;
const NARROW_MARGIN: f32 = space::S16;
/// How long nothing has changed when the picture is drawn with all care, and not only what is seen of it.
const REST: Duration = Duration::from_millis(150);
/// The most pixels of a drawing that has to follow the user.
const ROUGH_PIXELS: f64 = 1.5e6;

/// The keys of FR-45 while an image is edited. Those of the viewer that do something to the file are not here.
pub fn keys() -> Vec<KeyBinding> {
    let view = Some(EDITOR);
    // Where the user writes, every key is for the text (FR-45/AC-2).
    let free = format!("{EDITOR} && !{WRITING}");
    let free = Some(free.as_str());
    let outside = format!("{EDITOR} && !{CONTROL} && !{WRITING}");
    let trim = Some(trim::TRIM_EDITOR);
    vec![
        KeyBinding::new("ctrl-z", Undo, trim),
        KeyBinding::new("ctrl-y", Redo, trim),
        KeyBinding::new("ctrl-shift-z", Redo, trim),
        KeyBinding::new("ctrl-s", SaveAs, trim),
        KeyBinding::new("pageup", Previous, trim),
        KeyBinding::new("pagedown", Next, trim),
        KeyBinding::new("ctrl-z", Undo, view),
        KeyBinding::new("ctrl-y", Redo, view),
        KeyBinding::new("ctrl-shift-z", Redo, view),
        KeyBinding::new("ctrl-s", SaveAs, view),
        KeyBinding::new("ctrl-p", PrintFile, view),
        KeyBinding::new("enter", Accept, Some(&outside)),
        KeyBinding::new("pageup", Previous, free),
        KeyBinding::new("pagedown", Next, free),
        KeyBinding::new("+", ZoomIn, free),
        // The same key without Shift, where they share one.
        KeyBinding::new("=", ZoomIn, free),
        KeyBinding::new("-", ZoomOut, free),
        KeyBinding::new("ctrl-left", PanLeft, free),
        KeyBinding::new("ctrl-right", PanRight, free),
        KeyBinding::new("ctrl-up", PanUp, free),
        KeyBinding::new("ctrl-down", PanDown, free),
    ]
}

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What every editor has at the end of its title bar.
struct Acts {
    can_undo: bool,
    can_redo: bool,
    can_save: bool,
    /// Whether a line goes after the first two.
    has_line: bool,
    /// Something else, before the last two.
    extra: Option<AnyElement>,
    undo: Press,
    redo: Press,
    leave: Press,
    save: Press,
}

/// The title bar of an editor. The words of the last two give way to icons before the name of the file has no room.
fn bar_of(name: SharedString, acts: Acts, window: &Window, cx: &App) -> TitleBar {
    let (leave_label, save_label) = (t(cx, "edit-leave"), t(cx, "edit-save"));
    let icons = 2 + usize::from(acts.extra.is_some());
    let words = Button::width_of(&leave_label, window) + Button::width_of(&save_label, window);
    let line = if acts.has_line { LINE_ROOM } else { 0.0 };
    let taken = frame::CONTROLS_WIDTH + icons as f32 * (sizes::ICON_BUTTON + space::S4) + line;
    // The rest is what is before the name and around the first of the two.
    let room = window.viewport_size().width - px(taken + space::S16 + space::S16) - words;
    let has_words = room >= px(NAME_ROOM);

    let undo = IconButton::new("undo", Icon::Undo, t(cx, "edit-undo"))
        .shortcut(t(cx, "shortcut-undo"))
        .disabled(!acts.can_undo)
        .on_click(acts.undo);
    let redo = IconButton::new("redo", Icon::Redo, t(cx, "edit-redo"))
        .shortcut(t(cx, "shortcut-redo"))
        .disabled(!acts.can_redo)
        .on_click(acts.redo);
    let save = Button::new("edit-save", save_label)
        .kind(ButtonKind::Primary)
        .compact(!has_words)
        .shortcut(t(cx, "shortcut-save"))
        .disabled(!acts.can_save)
        .on_click(acts.save);
    let save = if has_words {
        save
    } else {
        save.icon(Icon::SaveAs)
    };
    let bar = TitleBar::new(name);
    let (bar, leave) = if has_words {
        let leave = Button::new("edit-leave", leave_label).on_click(acts.leave);
        (bar, Some(div().mx(px(space::S4)).child(leave)))
    } else {
        let back = IconButton::new("edit-leave", Icon::Previous, leave_label).on_click(acts.leave);
        (bar.back(back), None)
    };
    bar.actions(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .child(undo)
            .child(redo)
            .when(acts.has_line, |bar| bar.child(separator(cx)))
            .children(acts.extra)
            .children(leave)
            .child(save),
    )
}

pub enum EditorEvent {
    /// The user wants to go back to the image as it is.
    Leave,
    /// The user wants to save what is on screen.
    Save,
    /// The pixels of the image could not be brought.
    Failed(Error),
}

impl EventEmitter<EditorEvent> for ImageEditor {}

/// What is drawn: two drawings with the same one are parts of the same picture.
type Look = (EditDoc, Shown);

/// A drawing that is needed now.
#[derive(Clone, PartialEq)]
struct Want {
    look: Look,
    drawing: Drawing,
    is_rough: bool,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// It takes so little that it always ends, so that the picture goes on moving while the user moves something.
    Quick,
    /// What is seen, with all care.
    Seen,
    /// What is around it or under it. Nobody misses it yet.
    Spare,
}

impl Want {
    fn part(&self) -> Part {
        Part {
            geometry: self.look.0.geometry,
            shown: self.look.1,
            drawing: self.drawing,
            is_rough: self.is_rough,
        }
    }
}

/// A drawing in progress. It stops if this goes away.
struct Running {
    want: Want,
    stop: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Pixels ready to be painted.
#[derive(Clone)]
struct Layer {
    pixels: Arc<RenderImage>,
    /// The part of the picture that they are.
    drawing: Drawing,
    look: Look,
    /// How the picture was seen then. If it has another size now, it goes on so until the new one is drawn.
    view: Viewport,
    /// They were drawn with less care.
    is_rough: bool,
    /// They are of the viewer, which frees them.
    is_lent: bool,
}

/// What an editor starts from.
pub struct Start {
    pub name: SharedString,
    pub info: ImageInfo,
    pub images: Arc<dyn ImageSource>,
    /// What the viewer has on screen.
    pub pixels: Arc<RenderImage>,
    pub drawing: Drawing,
    pub notice: Entity<FileNotice>,
}

/// What a text takes, and where its letters are.
type Laid = ([f64; 2], Layout);

pub struct ImageEditor {
    name: SharedString,
    info: ImageInfo,
    focus: FocusHandle,
    more: Entity<MenuButton>,
    notice: Entity<FileNotice>,
    session: Session,
    /// Nothing until the pixels of the image arrive.
    canvas: Option<Arc<Canvas>>,
    /// They take long enough to say so.
    is_slow: bool,
    viewport: Viewport,
    /// Where the stage is in the window.
    place: Bounds<Pixels>,
    /// The whole picture. It is under `detail`, so that there is always something to see.
    base: Option<Layer>,
    /// The part that is seen, with its exact size.
    detail: Option<Layer>,
    /// There is only one at a time, and the next one is of how things are when it starts.
    running: Option<Running>,
    /// The last one that could not be made.
    failed: Option<Want>,
    /// The user has been told that what is seen is not how the picture is.
    has_said_failure: bool,
    /// Until it ends, the picture may be about to change again.
    moving: Option<Task<()>>,
    drag: Option<Drag>,
    /// Where the pointer was the last time that it moved something, or when it took it.
    pointer: Point<Pixels>,
    window: AnyWindowHandle,
    turns: Turns,
    /// Where the letters of each text are, what it takes, and of which text that is. Nothing if it cannot be worked out.
    layouts: HashMap<u32, (Text, Option<Laid>)>,
    /// Those that are being worked out.
    laying: HashMap<u32, Task<()>>,
    /// The places of the letters cannot be worked out, for the tests.
    #[cfg(test)]
    pub fails_to_lay_out: bool,
    /// The text that the user is writing.
    typing: Option<Typing>,
    /// The last text ended because the user saves.
    is_ended_by_save: bool,
    /// How many steps there have been while writing, so that each one has a number.
    pieces: u32,
    /// The focus of each stroke, text and shape.
    objects: HashMap<u32, FocusHandle>,
    /// The pointer is over an object that it can take.
    is_over_object: bool,
    controls: Controls,
    /// The user is choosing a colour that is none of those that are offered.
    is_picking: bool,
    regional: Option<Regional>,
    /// How many times the picture has changed, and the last of them that is on screen, for the trace.
    changes: u64,
    answered: u64,
}

impl ImageEditor {
    pub fn new(start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Start {
            name,
            info,
            images,
            pixels,
            drawing,
            notice,
        } = start;
        let picture = [info.width, info.height];
        let session = Session::new(picture);
        let viewport = Viewport::with_margin(picture, first_stage(window), margin(window));
        tell_stage(viewport.stage());
        let focus = cx.focus_handle();
        let base = Layer {
            pixels,
            drawing,
            look: session.shown(),
            view: viewport,
            is_rough: false,
            is_lent: true,
        };
        cx.on_release_in(window, |this, window, cx| {
            for layer in [this.base.take(), this.detail.take()] {
                free(layer, window, cx);
            }
        })
        .detach();
        // Also if the window is gone.
        cx.on_release(|this, cx| {
            // A drawing that has not begun has it too.
            this.running = None;
            if let Some(canvas) = this.canvas.take() {
                free_later(canvas, cx);
            }
        })
        .detach();
        let this = Self {
            more: edit_menu(&focus, window, cx),
            name,
            info,
            focus,
            notice,
            session,
            canvas: None,
            is_slow: false,
            viewport,
            place: Bounds::default(),
            base: Some(base),
            detail: None,
            running: None,
            failed: None,
            has_said_failure: false,
            moving: None,
            drag: None,
            pointer: Point::default(),
            window: window.window_handle(),
            turns: Turns::default(),
            layouts: HashMap::new(),
            laying: HashMap::new(),
            #[cfg(test)]
            fails_to_lay_out: false,
            typing: None,
            is_ended_by_save: false,
            pieces: 0,
            objects: HashMap::new(),
            is_over_object: false,
            controls: Controls::new(window, cx),
            is_picking: false,
            regional: None,
            changes: 0,
            answered: 0,
        };
        this.load(images.picture(None), cx);
        this
    }

    /// Asks for what has to be known only once.
    fn load(&self, picture: Pending<Picture>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let canvas = match received(picture.await) {
                Ok(picture) => {
                    let made = cx.background_spawn(async move { Canvas::new(picture) });
                    made.await
                }
                Err(error) => Err(error),
            };
            let canvas = canvas.map(Arc::new);
            // If the editor does not want it, or is gone, this is the last one who has it.
            let mine = canvas.as_ref().ok().cloned();
            let _ = this.update(cx, |this, cx| match canvas {
                Ok(canvas) if canvas.picture().size == [this.info.width, this.info.height] => {
                    trace::event("edit_ready");
                    this.info.has_alpha = canvas.picture().has_alpha;
                    this.give_fonts(&canvas, cx);
                    this.canvas = Some(canvas);
                    this.follow_texts(cx);
                    cx.notify();
                }
                // It is another file with the same name.
                Ok(_) => cx.emit(EditorEvent::Failed(Error::new(
                    ErrorKind::Damaged,
                    "it has another size now",
                ))),
                Err(error) => cx.emit(EditorEvent::Failed(error)),
            });
            if let Some(mine) = mine {
                cx.update(|cx| free_later(mine, cx));
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOADING_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.is_slow = true;
                cx.notify();
            });
        })
        .detach();
        let regional = cx.global::<SaveTools>().0.regional();
        cx.spawn(async move |this, cx| {
            if let Ok(regional) = received(regional.await) {
                let _ = this.update(cx, |this, cx| {
                    this.regional = Some(regional);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Whether something would be lost by leaving. What is still to be done may be an edit: who needs to be sure waits for it
    /// with [`Self::when_done`].
    pub fn is_edited(&self) -> bool {
        self.session.is_edited() || self.is_busy()
    }

    /// What there is to save, and its size. It is only for when nothing is left to do. Nothing if there is nothing, or if it is not known yet.
    pub fn take_edits(&mut self, cx: &mut Context<Self>) -> Option<(Edited, Size)> {
        self.stop_typing(cx);
        let canvas = self.canvas.as_ref().filter(|_| self.session.is_edited())?;
        let picture = canvas.picture().clone();
        // The frame is what the user sees that will be saved.
        self.act(Session::apply, cx);
        let edited = Edited {
            picture,
            doc: self.session.edited(),
        };
        Some((edited, self.session.size()))
    }

    /// What there is to print, as it is on screen, and the pixels if they have arrived. Nothing changes in the editor.
    pub fn to_print(&self) -> (EditDoc, Option<Arc<Canvas>>) {
        (self.session.edited(), self.canvas.clone())
    }

    #[cfg(test)]
    pub fn objects_for_test(&self) -> &[leview_core::edit::Object] {
        self.session.objects()
    }

    #[cfg(test)]
    pub fn choose_font_for_test(&mut self, font: &str, cx: &mut Context<Self>) {
        self.restyle(&session::Look::Font(font.to_owned()), None, cx);
    }

    #[cfg(test)]
    pub fn press_key_for_test(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press_typing_key(event, window, cx);
    }

    /// What a button does with the text or with everything, in its turn as when it is pressed.
    #[cfg(test)]
    pub fn act_for_test(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let what = what.to_owned();
        self.in_turn(false, window, cx, move |this, window, cx| {
            match what.as_str() {
                "new" => this.accept(window, cx),
                "bold" => this.restyle(&session::Look::Bold(true), None, cx),
                "undo" => this.undo(cx),
                "save" => this.save(cx),
                "draw" => this.choose(Tool::Draw, cx),
                "delete" => this.delete_object(window, cx),
                what => panic!("{what}"),
            }
        });
    }

    #[cfg(test)]
    pub fn shown_size(&self) -> Size {
        self.session.shown_size()
    }

    /// The size of the drawing that is seen, and whether it was made with less care.
    #[cfg(test)]
    pub fn drawn_size(&self) -> (Size, bool) {
        let layer = self.detail.as_ref().or(self.base.as_ref());
        layer.map_or(([0, 0], true), |layer| (layer.drawing.out, layer.is_rough))
    }

    #[cfg(test)]
    pub fn canvas_for_test(&self) -> std::sync::Weak<Canvas> {
        self.canvas.as_ref().map(Arc::downgrade).unwrap_or_default()
    }

    pub fn can_save(&self) -> bool {
        self.canvas.is_some() && self.is_edited()
    }

    /// Something was done: the picture follows it.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let size = self.session.shown_size();
        if size != self.viewport.picture() {
            self.viewport.set_picture(size);
        }
        cx.notify();
    }

    /// Does something that the user has asked for.
    fn act(&mut self, act: impl FnOnce(&mut Session), cx: &mut Context<Self>) {
        let (before, was_framing) = (self.session.shown(), self.session.is_framing());
        act(&mut self.session);
        if self.session.is_framing() != was_framing {
            // It is another picture, and all of it is seen.
            self.viewport.show_whole();
        }
        if self.typing.is_some() {
            self.sync_typing(cx);
        } else {
            self.follow_texts(cx);
        }
        if self.session.shown() != before {
            self.changes += 1;
            trace::count("edit_input", self.changes);
            self.moving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let _ = this.update(cx, |this, cx| {
                    this.moving = None;
                    cx.notify();
                });
            }));
        }
        self.changed(cx);
    }

    /// Whether some of the pixels that are here are of the picture as it is now, and enough.
    fn is_there(&self, look: &Look, is_enough: impl Fn(&Layer) -> bool) -> bool {
        let mut layers = [&self.base, &self.detail].into_iter().flatten();
        layers.any(|layer| layer.look == *look && is_enough(layer))
    }

    /// The drawing of what is seen, if it is not there as it should be. While the picture may change again, it is enough
    /// with less care.
    fn wanted_first(&self, look: &Look, canvas: &Canvas) -> Option<Want> {
        let view = &self.viewport;
        let want = |drawing, is_rough, kind| Want {
            look: look.clone(),
            drawing,
            is_rough,
            kind,
        };
        let seen = want(view.visible_drawing(), false, Kind::Seen);
        if self.moving.is_none() {
            let is_right = |layer: &Layer| !layer.is_rough && view.is_covered_by(layer.drawing);
            return (!self.is_there(look, is_right)).then_some(seen);
        }
        let rough = view.rough_drawing(ROUGH_PIXELS);
        if self.is_there(look, |layer| view.is_shown_by(layer.drawing, rough)) {
            None
        } else if canvas.has(&seen.part()) {
            // Only its colours are left to do, and they take little.
            Some(Want {
                kind: Kind::Quick,
                ..seen
            })
        } else {
            Some(want(rough, true, Kind::Quick))
        }
    }

    /// What nobody misses yet: what is around what is seen, and then the whole picture that is under it. Not while the
    /// picture may change again.
    fn wanted_later(&self, look: &Look) -> Option<Want> {
        if self.moving.is_some() {
            return None;
        }
        let view = &self.viewport;
        let is_served = |layer: &Layer| !layer.is_rough && view.is_served_by(layer.drawing);
        let is_right = |base: &Layer| base.look == *look && !base.is_rough;
        let drawing = if !self.is_there(look, is_served) {
            view.drawing()
        } else if !self.base.as_ref().is_some_and(is_right) {
            let size = view.picture();
            Drawing::whole(size, fitted(size, view.stage()))
        } else {
            return None;
        };
        Some(Want {
            look: look.clone(),
            drawing,
            is_rough: false,
            kind: Kind::Spare,
        })
    }

    /// The last change is on screen in the frame after the next one.
    fn answer(&mut self, change: u64, window: &Window) {
        if change > self.answered {
            self.answered = change;
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, _| trace::count("edit_response", change));
            });
        }
    }

    /// Asks for a drawing if what is on screen is not as it should be. It is called before each frame, and when a drawing
    /// ends.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.canvas.clone() else {
            return;
        };
        let look = self.session.shown();
        self.uncover_base(&look, window, cx);
        let first = self.wanted_first(&look, &canvas);
        if first.is_none() {
            // Maybe it was already there, because the user has gone back.
            self.answer(self.changes, window);
            if self.has_said_failure {
                self.failed = None;
                self.take_back_failure(cx);
            }
        }
        // While what is seen cannot be drawn, neither is the rest: trying one after the other would never end.
        let wanted = first.clone().or_else(|| self.wanted_later(&look));
        let wanted = wanted.filter(|wanted| self.failed.as_ref() != Some(wanted));
        if let Some(running) = &self.running {
            // Another place or another zoom of the same picture waits: if each one stopped the one before, none would end
            // while the user moves the picture.
            let is_missed = running.want.kind == Kind::Spare && first.is_some();
            let is_old = running.want.kind != Kind::Quick && running.want.look != look;
            if is_missed || is_old {
                running.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let Some(want) = wanted else {
            return;
        };
        let view = self.viewport;
        let change = self.changes;
        let stop = Arc::<AtomicBool>::default();
        let (of, is_stopped) = (want.clone(), stop.clone());
        let task = cx.spawn_in(window, async move |this, cx| {
            let (part, doc, keeps) = (of.part(), of.look.0.clone(), of.kind != Kind::Spare);
            let drawn = cx.background_spawn(async move {
                let pixels = canvas.draw(&part, &doc, keeps, &is_stopped);
                // Here, because it may be the last one who has it.
                drop(canvas);
                pixels
            });
            let pixels = drawn.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = None;
                match pixels {
                    Ok(Some(pixels)) => this.drawn(of, change, view, pixels, window, cx),
                    Ok(None) => {}
                    Err(error) => this.not_drawn(of, &error, cx),
                }
                // Something may have changed in the meantime.
                this.follow(window, cx);
                cx.notify();
            });
        });
        self.running = Some(Running {
            want,
            stop,
            _task: task,
        });
    }

    /// Frees the part over the whole picture when nothing changes and the whole picture is as it should be. With less care, or
    /// with the size of another zoom, it would hide it.
    fn uncover_base(&mut self, look: &Look, window: &mut Window, cx: &mut Context<Self>) {
        let is_right = |base: &Layer| {
            base.look == *look && !base.is_rough && self.viewport.is_covered_by(base.drawing)
        };
        if self.moving.is_none() && self.base.as_ref().is_some_and(is_right) {
            free(self.detail.take(), window, cx);
        }
    }

    /// What is seen is again how the picture is.
    fn take_back_failure(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.has_said_failure) {
            self.notice.update(cx, |notice, cx| {
                notice.take_back(&Said::NotDrawn, cx);
            });
        }
    }

    /// What is on screen stays. If it is not how the picture is now, the user has to know it before saving.
    fn not_drawn(&mut self, want: Want, error: &Error, cx: &mut Context<Self>) {
        trace::failure("edit_draw_failed", error);
        if want.kind != Kind::Spare {
            self.has_said_failure = true;
            self.notice
                .update(cx, |notice, cx| notice.say(Some(Said::NotDrawn), cx));
        }
        self.failed = Some(want);
    }

    fn drawn(
        &mut self,
        want: Want,
        change: u64,
        view: Viewport,
        pixels: workers::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        let Want {
            look,
            drawing,
            is_rough,
            ..
        } = want;
        self.take_back_failure(cx);
        self.answer(change, window);
        let size = view.picture();
        let layer = Layer {
            pixels: to_image(pixels),
            drawing,
            look,
            view,
            is_rough,
            is_lent: false,
        };
        let is_whole = drawing.region == [0, 0, size[0], size[1]];
        // It would cover the new one with what was there before.
        let is_worse =
            |detail: &mut Layer| detail.look != layer.look || detail.is_rough && !layer.is_rough;
        let old = if is_whole {
            let detail = self.detail.take_if(is_worse);
            free(detail, window, cx);
            self.base.replace(layer)
        } else {
            self.detail.replace(layer)
        };
        free(old, window, cx);
    }

    fn zoom(&mut self, act: impl FnOnce(&mut Viewport), cx: &mut Context<Self>) {
        act(&mut self.viewport);
        cx.notify();
    }

    fn zoom_by_steps(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.zoom(
            |view| view.zoom_by(ZOOM_STEP.powi(steps), view.middle()),
            cx,
        );
    }

    fn whole(&self, number: u32) -> String {
        match &self.regional {
            Some(regional) => regional.whole(number.into()),
            None => number.to_string(),
        }
    }

    /// `2,560 × 1,440 px`.
    fn size_text(&self, cx: &App) -> SharedString {
        let [width, height] = self.session.size().map(|side| self.whole(side));
        t_with_all(
            cx,
            "edit-size-value",
            [("width", width), ("height", height)],
        )
    }

    /// What a button does. The pointer does not leave the focus on it, so that the keys go on being those of the editor.
    fn press<F: Fn(&mut Self, &mut Context<Self>) + 'static>(
        cx: &mut Context<Self>,
        act: F,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<F> {
        let this = cx.weak_entity();
        let act = Rc::new(act);
        move |event, window, cx| {
            let (act, is_keyboard) = (act.clone(), event.is_keyboard());
            let _ = this.update(cx, |this, cx| {
                this.in_turn(false, window, cx, move |this, window, cx| {
                    act(this, cx);
                    // It may be another object now, or none.
                    if !is_keyboard {
                        window.focus(&this.home(), cx);
                    }
                });
            });
        }
    }

    /// The pointer does not leave the focus on a control of the options either.
    fn leave_control(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.last_input_was_keyboard() {
            window.focus(&self.home(), cx);
        }
    }

    /// What the pointer has taken may not be there afterwards, so it lets go of it.
    fn undo(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.act(Session::undo, cx);
        self.leave_text(cx);
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.act(Session::redo, cx);
        self.leave_text(cx);
    }

    /// A step may have another tool, which has no place for a text that is being written.
    fn leave_text(&mut self, cx: &mut Context<Self>) {
        if self.session.tool() != Tool::Text {
            self.stop_typing(cx);
        }
    }

    /// Asks for what there is now to be saved. The text ends here, so that the keys that were still waiting write no more.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.canvas.is_some() && self.session.is_edited() {
            self.is_ended_by_save = self.typing.is_some();
            self.stop_typing(cx);
            cx.emit(EditorEvent::Save);
        }
    }

    fn choose(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.drag = None;
        self.stop_typing(cx);
        self.is_picking = false;
        self.act(|session| session.choose(tool), cx);
    }
}

/// For `xtask bench`, because the time that a drawing takes depends on it.
fn tell_stage([width, height]: Size) {
    trace::count("edit_stage_width", width.into());
    trace::count("edit_stage_height", height.into());
}

/// Frees the memory of a layer in the graphics card.
fn free(layer: Option<Layer>, window: &mut Window, cx: &mut App) {
    if let Some(layer) = layer.filter(|layer| !layer.is_lent) {
        cx.drop_image(layer.pixels, Some(window));
    }
}

/// Frees the pixels of an image out of the UI thread, for which it is too long.
fn free_later(canvas: Arc<Canvas>, cx: &App) {
    cx.background_spawn(async move { drop(canvas) }).detach();
}

fn margin(window: &Window) -> u32 {
    let margin = if is_narrow(window) {
        NARROW_MARGIN
    } else {
        MARGIN
    };
    (margin * window.scale_factor()).round() as u32
}

/// What the stage will have, more or less, until it is on screen and it is known.
fn first_stage(window: &Window) -> Size {
    let room = window.viewport_size();
    let beside = if is_narrow(window) { 0.0 } else { PANEL };
    let bars = sizes::TITLE_BAR + sizes::BAR_IMAGE;
    real_pixels(
        gpui::size(room.width - px(beside), room.height - px(bars)),
        window,
    )
}

impl ImageEditor {
    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> TitleBar {
        // Who closes the menu with the pointer goes on with what was being done.
        let home = self.home();
        self.more.update(cx, |more, _| more.set_view(home));
        let is_narrow = is_narrow(window);
        let acts = Acts {
            can_undo: self.session.can_undo(),
            can_redo: self.session.can_redo(),
            can_save: self.can_save(),
            has_line: true,
            extra: (!is_narrow).then(|| self.more.clone().into_any_element()),
            undo: Box::new(Self::press(cx, Self::undo)),
            redo: Box::new(Self::press(cx, Self::redo)),
            leave: Box::new(Self::press(cx, |_, cx| cx.emit(EditorEvent::Leave))),
            save: Box::new(Self::press(cx, Self::save)),
        };
        let bar = bar_of(self.name.clone(), acts, window, cx);
        if self.session.is_edited() && !is_narrow {
            bar.note(t(cx, "edit-unsaved"))
        } else {
            bar
        }
    }

    fn tools(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_nameless = window.viewport_size().width <= px(NAMELESS);
        let (now, is_framing) = (self.session.tool(), self.session.is_framing());
        let tools = [
            (Tool::Crop, "tool-crop", Icon::Crop, "edit-crop"),
            (Tool::Rotate, "tool-rotate", Icon::Rotate, "edit-rotate"),
            (Tool::Draw, "tool-draw", Icon::Draw, "edit-draw"),
            (Tool::Text, "tool-text", Icon::Text, "edit-text"),
            (Tool::Shapes, "tool-shapes", Icon::Shapes, "edit-shapes"),
            (Tool::Adjust, "tool-adjust", Icon::Adjust, "edit-adjust"),
            (
                Tool::Pixelate,
                "tool-pixelate",
                Icon::Pixelate,
                "edit-pixelate",
            ),
        ];
        let tools = tools.map(|(tool, id, icon, label)| {
            let label = t(cx, label);
            let button = if is_nameless {
                IconButton::new(id, icon, label)
            } else {
                IconButton::named(id, icon, label)
            };
            // After applying a crop, pressing it shows the whole picture again.
            let is_on = tool == now && (tool != Tool::Crop || is_framing);
            button
                .toggled(is_on)
                .on_click(Self::press(cx, move |this, cx| {
                    this.choose(tool, cx);
                }))
        });
        div()
            .id("tools")
            .role(Role::Group)
            .aria_label(t(cx, "edit-tools"))
            .flex()
            .gap(px(space::S4))
            .children(tools)
    }

    fn bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = div()
            .debug_selector(|| "bar".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .h(px(sizes::BAR_IMAGE))
            .px(px(space::S12))
            .bg(Theme::of(cx).colours.surface)
            .child(self.tools(window, cx))
            .child(div().flex_1());
        if is_narrow(window) {
            return bar;
        }
        let percent = format!("{:.0}", self.viewport.zoom() * 100.0);
        let level = t_with(cx, "image-percentage", "percent", percent);
        bar.child(
            IconButton::text("fit", t(cx, "image-fit"), t(cx, "image-fit-name"))
                .active(self.viewport.is_fitted())
                .on_click(Self::press(cx, |this, cx| this.zoom(Viewport::fit, cx))),
        )
        .child(
            IconButton::new("zoom-out", Icon::Minus, t(cx, "image-zoom-out"))
                .shortcut(t(cx, "shortcut-zoom-out"))
                .on_click(Self::press(cx, |this, cx| this.zoom_by_steps(-1, cx))),
        )
        .child(
            div()
                .id("zoom-level")
                .debug_selector(|| "zoom-level".to_owned())
                .role(Role::Label)
                .accessibility_id("zoom-level")
                // AccessKit names a label by its value.
                .aria_value(level.clone())
                .flex()
                .flex_none()
                .justify_center()
                .min_w(px(PERCENTAGE_WIDTH))
                .tabular()
                .child(level),
        )
        .child(
            IconButton::new("zoom-in", Icon::Plus, t(cx, "image-zoom-in"))
                .shortcut(t(cx, "shortcut-zoom-in"))
                .on_click(Self::press(cx, |this, cx| this.zoom_by_steps(1, cx))),
        )
    }
}

impl Render for ImageEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.viewport.set_margin(margin(window));
        self.follow_objects(cx);
        self.follow_options(window, cx);
        self.follow(window, cx);
        let is_narrow = is_narrow(window);
        let stage = self.stage(window, cx);
        let panel = self.panel(window, cx);
        let work = div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(is_narrow, |work| work.flex_col())
            .child(stage)
            .child(panel);
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(work)
            .child(self.bar(window, cx));
        let pan = |towards| move |this: &mut Self, cx: &mut Context<Self>| this.pan(towards, cx);
        let (left, right) = (pan([-1.0, 0.0]), pan([1.0, 0.0]));
        let (up, down) = (pan([0.0, -1.0]), pan([0.0, 1.0]));
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context(EDITOR)
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                this.in_turn(false, window, cx, |this, _, cx| this.undo(cx));
            }))
            .on_action(cx.listener(|this, _: &Redo, window, cx| {
                this.in_turn(false, window, cx, |this, _, cx| this.redo(cx));
            }))
            .on_action(cx.listener(|this, _: &Accept, window, cx| {
                this.in_turn(false, window, cx, |this, window, cx| {
                    if this.session.tool().has_objects() {
                        this.accept(window, cx);
                    } else {
                        this.act(Session::apply, cx);
                    }
                });
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let event = event.clone();
                this.in_turn(false, window, cx, move |this, window, cx| {
                    this.press_object_key(&event, window, cx);
                });
            }))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    let event = event.clone();
                    this.in_turn(false, window, cx, move |this, window, cx| {
                        this.change_keys(&event, window, cx);
                    });
                }),
            )
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| {
                this.in_turn(false, window, cx, |this, _, cx| this.save(cx));
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.in_turn(false, window, cx, |this, _, cx| this.zoom_by_steps(1, cx));
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.in_turn(false, window, cx, |this, _, cx| this.zoom_by_steps(-1, cx));
            }))
            .on_action(cx.listener(move |this, _: &PanLeft, window, cx| {
                this.in_turn(false, window, cx, move |this, _, cx| left(this, cx));
            }))
            .on_action(cx.listener(move |this, _: &PanRight, window, cx| {
                this.in_turn(false, window, cx, move |this, _, cx| right(this, cx));
            }))
            .on_action(cx.listener(move |this, _: &PanUp, window, cx| {
                this.in_turn(false, window, cx, move |this, _, cx| up(this, cx));
            }))
            .on_action(cx.listener(move |this, _: &PanDown, window, cx| {
                this.in_turn(false, window, cx, move |this, _, cx| down(this, cx));
            }))
            .child(WindowFrame::new(self.title_bar(window, cx), body))
    }
}
