//! Prints the image of a window, with what the user has done to it (FR-19). Design: `print-*`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Bounds, ContentMask, Context, Entity, EventEmitter, FocusHandle,
    Global, InteractiveElement, IntoElement, ParentElement, Pixels, Render, RenderImage, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, canvas, div, px,
    text,
};
use leview_core::edit::EditDoc;
use leview_core::picture::{Size, fitted};
use leview_core::print::{DENSITY, Details, Fit, Layout, Options, Page, Printer, Reason, Trouble};
use leview_core::viewport::Drawing;
use leview_core::{Error, trace};
use leview_image::compose::{Part, Shown};

use crate::app::Underway;
use crate::editor::canvas::Canvas;
use crate::editor::save_dialog::{caption, hint, mistake, part};
use crate::i18n::{t, t_with};
use crate::opening::received;
use crate::printing::{Answer, News, Order, Printers, Teller, WindowsPrinters};
use crate::saving::{Followed, Follower, follow};
use crate::ui::button::Button;
use crate::ui::choice::Segments;
use crate::ui::dialog::Dialog;
use crate::ui::frame::native_handle;
use crate::ui::icon::Icon;
use crate::ui::number_field::{NumberEvent, NumberField};
use crate::ui::progress::ProgressBar;
use crate::ui::select::{Choice, Chosen, Select};
use crate::ui::tokens::{Theme, colour, size as sizes, space};
use crate::viewer::image::{ImageSource, to_image};
use crate::viewer::paint::{Drawn, Painted, on_screen};

/// The whole dialog, and its part with the options. In design pixels.
const WIDTH: f32 = 900.0;
const OPTIONS: f32 = 320.0;
/// The largest sheet, and the highest one when the options go under it.
const SHEET: [f32; 2] = [510.0, 467.0];
const LOW_SHEET: f32 = 160.0;
/// The least of the part with the options, so that it does not jump when it has less to say.
const HEIGHT: f32 = 480.0;
const COPIES_WIDTH: f32 = 96.0;
/// More than what people print from a photo.
pub const MOST_COPIES: u32 = 99;
/// The longest side of the picture that is drawn to be looked at.
const PREVIEW: u32 = 2000;
/// Paper is white in both themes.
const PAPER: u32 = 0xFFFFFF;
/// A printer that takes less than this to say how it is needs no text that blinks. Most take a little less than a second.
const PREPARING: Duration = Duration::from_millis(1500);

/// A4, until it is known which paper there is.
const SOME_PAGE: Page = Page {
    paper: [4960, 7016],
    printable: [0, 0, 4960, 7016],
    density: [600, 600],
};

/// Who prints the images of the program.
pub struct PrintTools(pub Arc<dyn Printers>);

impl Global for PrintTools {}

impl PrintTools {
    pub fn windows() -> Self {
        // Without a program there is no process, and that is told as any other failure of one.
        let program = std::env::current_exe().unwrap_or_default();
        Self(Arc::new(WindowsPrinters::new(program)))
    }
}

/// Before the program says otherwise, nothing is printed.
impl Default for PrintTools {
    fn default() -> Self {
        Self(Arc::new(Nobody))
    }
}

struct Nobody;

impl Printers for Nobody {
    fn list(&self) -> Answer<Vec<Printer>> {
        futures_channel::oneshot::channel().1
    }

    fn describe(&self, _: String) -> Answer<Details> {
        futures_channel::oneshot::channel().1
    }

    fn print(&self, _: Order, _: Followed, _: Teller) -> Answer<()> {
        futures_channel::oneshot::channel().1
    }

    fn bring_forward(&self, _: u32) {}
}

/// What is printed.
pub struct Subject {
    pub name: SharedString,
    /// The size of the picture with its edits.
    pub size: Size,
    /// Its dots per inch, in hundredths, if it says them.
    pub density: Option<[u32; 2]>,
    pub edit: EditDoc,
    /// The pixels, if somebody has them already.
    pub canvas: Option<Arc<Canvas>>,
    pub images: Arc<dyn ImageSource>,
    /// The frame on screen, if it moves.
    pub frame: Option<u32>,
}

impl Subject {
    fn density(&self) -> [f64; 2] {
        // On its side, what was across is down.
        let density = self
            .density
            .map(|density| self.edit.geometry.turned(density));
        density.map_or([DENSITY; 2], |density| {
            density.map(|side| f64::from(side) / 100.0)
        })
    }
}

pub enum PrintEvent {
    /// The user does not want to print.
    Closed,
    /// The printer has it.
    Sent(SharedString),
    /// It could not be printed.
    Failed(SharedString, Reason),
    /// There are no pixels to print.
    NoPicture(Error),
    /// It has ended, and the user wanted to close the window.
    CloseWindow,
}

impl EventEmitter<PrintEvent> for PrintDialog {}

/// What is on its way to a printer.
struct Sending {
    follower: Follower,
    percent: u8,
    /// Another one of Leview is still on its way to the same printer.
    is_queued: bool,
    /// The printer asks something in a window of this process.
    asking: Option<u32>,
    /// The process of the printer, if it cannot ask until the user helps.
    needs_user: Option<u32>,
    /// The window closes when it ends.
    is_leaving: bool,
}

pub struct PrintDialog {
    subject: Subject,
    focus: FocusHandle,
    /// Nothing until Windows says which ones there are.
    printers: Option<Result<Vec<Printer>, Reason>>,
    printer: Entity<Select>,
    /// The chosen one, and what it says of itself.
    chosen: SharedString,
    details: Option<Result<Details, Reason>>,
    asking: Option<Task<()>>,
    copies: Entity<NumberField>,
    is_landscape: bool,
    fit: Fit,
    sending: Option<Sending>,
    /// The picture to be looked at, with the size that it was drawn with.
    preview: Option<(Arc<RenderImage>, Size)>,
    /// The size with which it is being drawn. It stops if this goes away.
    drawing: Option<(Size, Task<()>, Arc<AtomicBool>)>,
    is_slow: bool,
    _events: [Subscription; 3],
}

impl PrintDialog {
    pub fn new(subject: Subject, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let printer = Select::new("print-printer", "print-printer", window, cx);
        let no_unit = SharedString::default();
        let copies = NumberField::new(
            "print-copies",
            "print-copies",
            1,
            MOST_COPIES,
            no_unit,
            window,
            cx,
        );
        let events = [
            cx.subscribe(&printer, |this, _, Chosen(name), cx| {
                if this.sending.is_none() && this.chosen != *name {
                    this.choose(name.clone(), cx);
                }
            }),
            cx.subscribe_in(&copies, window, |this, _, event, window, cx| match event {
                NumberEvent::Changed(_) => cx.notify(),
                NumberEvent::Entered => this.accept(window, cx),
                NumberEvent::Begun | NumberEvent::Done => {}
            }),
            // What it says of a printer that waits depends on where the user is.
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        cx.on_release_in(window, |this, window, cx| {
            if let Some((image, _)) = this.preview.take() {
                cx.drop_image(image, Some(window));
            }
        })
        .detach();
        cx.on_release(|this, cx| {
            this.stop_drawing();
            // Freeing the pixels of a large image is too long for the UI thread.
            let canvas = this.subject.canvas.take();
            cx.background_spawn(async move { drop(canvas) }).detach();
        })
        .detach();
        let [width, height] = subject.size;
        let this = Self {
            focus: cx.focus_handle(),
            printers: None,
            printer,
            chosen: SharedString::default(),
            details: None,
            asking: None,
            copies,
            is_landscape: width > height,
            fit: Fit::Page,
            sending: None,
            preview: None,
            drawing: None,
            is_slow: false,
            _events: events,
            subject,
        };
        window.focus(&this.focus, cx);
        this.load(cx);
        this
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn load(&self, cx: &mut Context<Self>) {
        let printers = cx.global::<PrintTools>().0.list();
        cx.spawn(async move |this, cx| {
            let printers = printers.await.unwrap_or(Err(Reason::Other));
            let _ = this.update(cx, |this, cx| this.know(printers, cx));
        })
        .detach();
        if self.subject.canvas.is_none() {
            let picture = self.subject.images.picture(self.subject.frame);
            cx.spawn(async move |this, cx| {
                let canvas = match received(picture.await) {
                    Ok(picture) => {
                        let made = cx.background_spawn(async move { Canvas::new(picture) });
                        made.await.map(Arc::new)
                    }
                    Err(error) => Err(error),
                };
                // If nobody wants it any more, this is the last one who has it.
                let mine = canvas.as_ref().ok().cloned();
                let _ = this.update(cx, |this, cx| match canvas {
                    Ok(canvas) => {
                        this.subject.canvas = Some(canvas);
                        cx.notify();
                    }
                    Err(error) => {
                        trace::failure("print_picture_failed", &error);
                        cx.emit(PrintEvent::NoPicture(error));
                    }
                });
                cx.background_spawn(async move { drop(mine) }).detach();
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PREPARING).await;
            let _ = this.update(cx, |this, cx| {
                this.is_slow = true;
                cx.notify();
            });
        })
        .detach();
    }

    /// Windows has said which printers there are.
    fn know(&mut self, printers: Result<Vec<Printer>, Reason>, cx: &mut Context<Self>) {
        let all = printers.as_deref().unwrap_or_default();
        let first = all.iter().find(|printer| printer.is_default);
        let first = first.or(all.first()).map(|printer| printer.name.clone());
        let choices = all.iter().map(|printer| Choice {
            name: printer.name.clone().into(),
            font: None,
        });
        let choices = choices.collect();
        self.printer.update(cx, |select, cx| {
            select.set_choices(choices, |_, _| Task::ready(false), cx);
        });
        self.printers = Some(printers);
        if let Some(first) = first {
            self.choose(first.into(), cx);
        }
        cx.notify();
    }

    fn choose(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.printer
            .update(cx, |select, cx| select.follow(&name, cx));
        self.details = None;
        let details = cx.global::<PrintTools>().0.describe(name.to_string());
        self.chosen = name;
        // What another one was about to say does not matter any more.
        self.asking = Some(cx.spawn(async move |this, cx| {
            let details = details.await.unwrap_or(Err(Reason::Other));
            let _ = this.update(cx, |this, cx| {
                this.details = Some(details);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The sheet with the chosen orientation.
    fn page(&self) -> Page {
        let pages = match &self.details {
            Some(Ok(details)) => details.pages,
            _ => {
                let Page {
                    paper: [width, height],
                    density,
                    ..
                } = SOME_PAGE;
                let lying = Page {
                    paper: [height, width],
                    printable: [0, 0, height, width],
                    density,
                };
                [SOME_PAGE, lying]
            }
        };
        pages[usize::from(self.is_landscape)]
    }

    fn layout(&self, page: &Page) -> Layout {
        page.lay_out(self.subject.size, self.subject.density(), self.fit)
    }

    fn copies(&self, cx: &App) -> Option<u16> {
        let copies = self.copies.read(cx).number(cx)?;
        let is_right = (1..=MOST_COPIES).contains(&copies);
        copies.try_into().ok().filter(|_| is_right)
    }

    /// Whether there is all that is needed to print.
    fn is_ready(&self, cx: &App) -> bool {
        self.sending.is_none()
            && self.subject.canvas.is_some()
            && matches!(self.details, Some(Ok(_)))
            && self.copies(cx).is_some()
    }

    fn has_no_printer(&self) -> bool {
        matches!(&self.printers, Some(printers) if printers.as_ref().is_ok_and(Vec::is_empty) || printers.is_err())
    }

    /// What Enter and the main button do.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_no_printer() {
            return cx.emit(PrintEvent::Closed);
        }
        let (Some(canvas), Some(copies)) = (self.subject.canvas.clone(), self.copies(cx)) else {
            return;
        };
        if !self.is_ready(cx) {
            return;
        }
        let printer = self.chosen.clone();
        let order = Order {
            picture: canvas.picture().clone(),
            edit: self.subject.edit.clone(),
            density: self.subject.density(),
            printer: printer.to_string(),
            options: Options {
                copies,
                is_landscape: self.is_landscape,
            },
            fit: self.fit,
            title: self.subject.name.to_string(),
            window: native_handle(window),
        };
        let (follower, mut progress, followed) = follow();
        self.sending = Some(Sending {
            follower,
            percent: 0,
            is_queued: false,
            asking: None,
            needs_user: None,
            is_leaving: false,
        });
        self.copies
            .update(cx, |copies, cx| copies.disable(true, cx));
        // The control that had it does nothing now.
        window.focus(&self.focus, cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Ok(percent) = progress.recv().await {
                let told = this.update(cx, |this, cx| {
                    if let Some(sending) = &mut this.sending {
                        sending.percent = percent;
                        cx.notify();
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        let (teller, mut news) = futures_channel::mpsc::unbounded();
        // Also without windows, the program stays until the printer has it all, or has stopped and nothing of it is left.
        let underway = Underway::new(cx);
        cx.spawn(async move |this, cx| {
            while let Ok(news) = news.recv().await {
                // It goes on until the end, although the dialog is gone.
                let _ = this.update(cx, |this, cx| {
                    if let Some(sending) = &mut this.sending {
                        match news {
                            News::Queued(is_queued) => sending.is_queued = is_queued,
                            News::Asking(process) => {
                                sending.asking = process;
                                // It was for this.
                                sending.needs_user = None;
                            }
                            News::NeedsUser(process) => sending.needs_user = process,
                        }
                        cx.notify();
                    }
                });
            }
            drop(underway);
        })
        .detach();
        let sent = cx.global::<PrintTools>().0.print(order, followed, teller);
        cx.spawn(async move |this, cx| {
            let sent = sent.await.unwrap_or(Err(Reason::Other));
            cx.update(|_| {
                // The driver may have opened a window over ours and ended without closing it.
                leview_win::window::free_own();
            });
            let _ = this.update(cx, |this, cx| this.ended(printer, sent, cx));
        })
        .detach();
    }

    fn ended(&mut self, printer: SharedString, sent: Result<(), Reason>, cx: &mut Context<Self>) {
        let sending = self.sending.take();
        self.copies
            .update(cx, |copies, cx| copies.disable(false, cx));
        cx.notify();
        let is_leaving = sending.is_some_and(|sending| sending.is_leaving);
        match sent {
            // The user has to know that there is nothing on paper before the window goes.
            Err(reason) if reason != Reason::Cancelled => {
                cx.emit(PrintEvent::Failed(printer, reason));
            }
            _ if is_leaving => cx.emit(PrintEvent::CloseWindow),
            Ok(()) => cx.emit(PrintEvent::Sent(printer)),
            // The user has said no to what the printer asked, and may want another one.
            Err(_) => {}
        }
    }

    /// What Escape and Cancel do. It does not wait for a printer that may not answer.
    fn cancel(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.printer.update(cx, Select::put_away) {
            return;
        }
        if let Some(sending) = &self.sending {
            sending.follower.cancel();
        }
        cx.emit(PrintEvent::Closed);
    }

    /// Whether the printer is still taking the image.
    pub fn is_working(&self) -> bool {
        self.sending.is_some()
    }

    /// Whether the window can close. The first time, it waits until the printer has everything. The second one, nothing is
    /// printed.
    pub fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(sending) = &mut self.sending else {
            return true;
        };
        if std::mem::replace(&mut sending.is_leaving, true) {
            sending.follower.cancel();
            return true;
        }
        cx.notify();
        false
    }

    fn stop_drawing(&mut self) {
        if let Some((_, _, stop)) = self.drawing.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Draws the picture with the size that it has on the sheet, if it is not there.
    fn follow_preview(&mut self, wanted: Size, window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.subject.canvas.clone() else {
            return;
        };
        let is_there = self
            .preview
            .as_ref()
            .is_some_and(|(_, size)| *size == wanted);
        let is_coming = self
            .drawing
            .as_ref()
            .is_some_and(|(size, ..)| *size == wanted);
        if is_there || is_coming {
            return;
        }
        self.stop_drawing();
        let edit = self.subject.edit.clone();
        let part = Part {
            geometry: edit.geometry,
            shown: Shown::Result,
            drawing: Drawing::whole(self.subject.size, wanted),
            is_rough: false,
        };
        let stop = Arc::<AtomicBool>::default();
        let is_stopped = stop.clone();
        let drawn = cx.background_spawn(async move {
            let drawn = canvas.draw(&part, &edit, false, &is_stopped);
            // Here, because it may be the last one who has it.
            drop(canvas);
            drawn
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match drawn {
                    Ok(Some(pixels)) => {
                        let old = this.preview.replace((to_image(pixels), wanted));
                        if let Some((old, _)) = old {
                            cx.drop_image(old, Some(window));
                        }
                        this.drawing = None;
                    }
                    Ok(None) => this.drawing = None,
                    // It would fail again, so it is as if it were still coming.
                    Err(error) => trace::failure("print_preview_failed", &error),
                }
                cx.notify();
            });
        });
        self.drawing = Some((wanted, task, stop));
    }

    /// The sheet with the picture where it will be, no larger than `room`.
    fn sheet(
        &mut self,
        room: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = self.page();
        let layout = self.layout(&page);
        let millimetres = page.millimetres().map(|side| side as f32);
        let times = (room[0] / millimetres[0]).min(room[1] / millimetres[1]);
        let sheet = millimetres.map(|side| (side * times).round().max(1.0));
        let scale = window.scale_factor();
        // From the dots of the paper to real pixels.
        let shown = [0, 1].map(|axis| f64::from(sheet[axis] * scale) / f64::from(page.paper[axis]));
        let place = |[left, top, width, height]: [f64; 4]| {
            [
                left * shown[0],
                top * shown[1],
                width * shown[0],
                height * shown[1],
            ]
        };
        let (whole, seen) = (place(layout.place), place(layout.seen));
        let wanted = [whole[2], whole[3]].map(|side| (side.round() as u32).max(1));
        let wanted = fitted(wanted, [PREVIEW; 2]);
        self.follow_preview(wanted, window, cx);
        let picture = self.preview.as_ref().map(|(pixels, out)| Drawn {
            base: Some(Painted {
                pixels: pixels.clone(),
                place: [whole[0] - seen[0], whole[1] - seen[1], whole[2], whole[3]],
                out: *out,
                covers: Vec::new(),
            }),
            detail: None,
            // What is seen through it is the paper.
            is_transparent: false,
        });
        let colours = Theme::of(cx).colours;
        let paint = move |paper: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let Some(picture) = picture else {
                return;
            };
            let seen = on_screen(paper, scale, seen);
            let mask = Some(ContentMask { bounds: seen });
            window.with_content_mask(mask, |window| picture.paint(seen, colours, window));
        };
        let label = t(cx, "print-preview");
        let paper = if self.is_landscape {
            "print-landscape"
        } else {
            "print-portrait"
        };
        let how = match self.fit {
            Fit::Page => "print-fit",
            Fit::Actual => "print-actual",
        };
        let how = format!("{}, {}", t(cx, paper), t(cx, how));
        let paper = div()
            .id("print-preview")
            .debug_selector(|| "print-preview".to_owned())
            .role(Role::Image)
            .accessibility_id("print-preview")
            .aria_label(label)
            .aria_description(how)
            .w(px(sheet[0]))
            .h(px(sheet[1]))
            .bg(colour(PAPER))
            .child(canvas(|_, _, _| {}, paint).size_full());
        div()
            .flex_none()
            .border_1()
            .border_color(colours.line)
            .child(paper)
    }

    fn options(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_busy = self.sending.is_some();
        let segments = |id,
                        label,
                        options: [(&'static str, &'static str); 2],
                        chosen: bool,
                        act: fn(&mut Self, bool),
                        cx: &mut Context<Self>| {
            let label = t(cx, label);
            let options = options.map(|(id, text)| (id, t(cx, text)));
            let this = cx.weak_entity();
            let segments = Segments::new(
                id,
                label.clone(),
                options.to_vec(),
                usize::from(chosen),
                move |place, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        // The pointer does not leave the focus on it, so that Enter prints.
                        if !window.last_input_was_keyboard() {
                            window.focus(&this.focus, cx);
                        }
                        if this.sending.is_none() {
                            act(this, place == 1);
                            cx.notify();
                        }
                    });
                },
            );
            part()
                .child(caption(label, cx))
                .child(segments.disabled(is_busy))
        };
        let orientation = segments(
            "print-orientation",
            "print-orientation",
            [
                ("print-portrait", "print-portrait"),
                ("print-landscape", "print-landscape"),
            ],
            self.is_landscape,
            |this, is_landscape| this.is_landscape = is_landscape,
            cx,
        );
        let fit = segments(
            "print-size",
            "print-size",
            [("print-fit", "print-fit"), ("print-actual", "print-actual")],
            self.fit == Fit::Actual,
            |this, is_actual| this.fit = if is_actual { Fit::Actual } else { Fit::Page },
            cx,
        );
        let wrong = self.copies(cx).is_none().then(|| {
            let text = t_with(cx, "print-copies-wrong", "most", MOST_COPIES);
            mistake("print-copies-error", text, cx)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::S16))
            .child(self.printer.clone())
            .child(
                part()
                    .child(div().w(px(COPIES_WIDTH)).child(self.copies.clone()))
                    .children(wrong),
            )
            .child(orientation)
            .child(fit)
            .into_any_element()
    }

    /// What has to be known before printing.
    fn notes(&self, cx: &App) -> Vec<AnyElement> {
        let warning = |id, key| hint(id, Icon::Warning, t(cx, key), cx);
        let trouble = match &self.details {
            Some(Ok(Details { trouble, .. })) => trouble.map(|trouble| {
                warning(
                    "print-trouble",
                    match trouble {
                        Trouble::Offline => "print-offline",
                        Trouble::Paused => "print-paused",
                        Trouble::NoPaper => "print-no-paper",
                        Trouble::Other => "print-stuck",
                    },
                )
            }),
            Some(Err(reason)) => Some(warning("print-unknown", text_of(*reason))),
            None => None,
        };
        let is_cut = self.layout(&self.page()).is_cut;
        let cut = is_cut.then(|| hint("print-cut", Icon::Info, t(cx, "print-cut"), cx));
        let is_waiting =
            self.printers.is_none() || self.details.is_none() || self.subject.canvas.is_none();
        let waiting = (self.is_slow && is_waiting && self.sending.is_none())
            .then(|| hint("print-preparing", Icon::Info, t(cx, "save-preparing"), cx));
        let leaving = self.sending.as_ref().filter(|sending| sending.is_leaving);
        let leaving =
            leaving.map(|_| hint("print-leaving", Icon::Info, t(cx, "print-leaving"), cx));
        [cut, trouble, waiting, leaving]
            .into_iter()
            .flatten()
            .map(|note| note.flex_none().into_any_element())
            .collect()
    }

    fn on(
        cx: &mut Context<Self>,
        act: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |window, cx| {
            let _ = this.update(cx, |this, cx| act(this, window, cx));
        }
    }
}

/// The key of the text of a reason.
pub fn text_of(reason: Reason) -> &'static str {
    match reason {
        Reason::Gone => "print-gone",
        Reason::NoPermission => "reason-no-permission",
        Reason::NoService => "print-no-service",
        Reason::NoFolder => "print-no-folder",
        Reason::NoRoom => "print-no-room",
        Reason::Crashed => "print-crashed",
        Reason::Silent => "print-silent",
        Reason::Cancelled | Reason::Other => "print-no-answer",
    }
}

impl Render for PrintDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size();
        let width = WIDTH.min(f32::from(room.width) - 2.0 * space::S16);
        // Without room for both, the options go under the sheet.
        let is_low = f32::from(room.width) < 2.0 * (OPTIONS + space::S16);
        let height =
            f32::from(room.height) - sizes::TITLE_BAR - 2.0 * space::S16 - 2.0 * space::S24;
        let sheet = if is_low {
            [width - 2.0 * space::S24, LOW_SHEET]
        } else {
            [width - OPTIONS - 2.0 * space::S24, height]
        };
        // Without its edge.
        let sheet = [0, 1].map(|axis| (sheet[axis] - 2.0).min(SHEET[axis]).max(1.0));
        let sheet = self.sheet(sheet, window, cx);
        let has_none = self.has_no_printer();
        let accept = if has_none {
            "print-close"
        } else {
            "print-accept"
        };
        let dialog = Dialog::new(
            self.focus.clone(),
            t(cx, "print-title"),
            SharedString::default(),
            t(cx, accept),
            Self::on(cx, Self::accept),
            Self::on(cx, Self::cancel),
            cx,
        )
        .width(WIDTH)
        .beside(sheet, OPTIONS, HEIGHT);
        if has_none {
            let service = match &self.printers {
                Some(Err(reason)) => text_of(*reason),
                _ => "print-no-printer-help",
            };
            let colours = Theme::of(cx).colours;
            let missing = div()
                .flex()
                .flex_col()
                .gap(px(space::S8))
                .child(hint(
                    "print-no-printer",
                    Icon::Warning,
                    t(cx, "print-no-printer"),
                    cx,
                ))
                .child(
                    div()
                        .text_color(colours.text_2)
                        .child(text!(t(cx, service))),
                );
            return dialog.content(missing).only_accept();
        }
        let progress = self.sending.as_ref().map(|sending| {
            let label = match sending {
                Sending {
                    is_queued: true, ..
                } => "print-waiting",
                Sending {
                    asking: Some(_), ..
                } => "print-asking",
                Sending {
                    needs_user: Some(_),
                    ..
                } => {
                    if window.is_window_active() {
                        "print-needs-front"
                    } else {
                        "print-needs-user"
                    }
                }
                _ => "print-sending",
            };
            let label = t(cx, label);
            // The user may have put another window over it, or Windows may not let it open in front of ours.
            let show = sending.asking.or(sending.needs_user).map(|process| {
                Button::new("print-show", t(cx, "print-show")).on_click(move |_, _, cx| {
                    cx.global::<PrintTools>().0.bring_forward(process);
                })
            });
            part()
                .gap(px(space::S8))
                .child(div().child(text!(label.clone())))
                .children(show)
                .child(ProgressBar::new("print-progress", label, sending.percent))
        });
        dialog
            .form(self.options(cx))
            .notes(t(cx, "save-notices"), self.notes(cx))
            .waiting(!self.is_ready(cx))
            .when_some(progress, Dialog::foot)
    }
}

/// Printers that have no paper, for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use futures_channel::oneshot;

    use super::*;

    type Ending = oneshot::Sender<Result<(), Reason>>;

    pub struct FakePrinters {
        /// Those that there are. The second one is the default one.
        pub names: Result<Vec<&'static str>, Reason>,
        pub trouble: Option<Trouble>,
        /// None of them answers when it is asked about its paper.
        pub is_deaf: bool,
        /// What was printed: `B: 2 landscape fit 400x300 at 96 a.jpg`.
        pub printed: Vec<String>,
        pub edits: Vec<EditDoc>,
        /// How the next one ends. If there is nothing, it is done.
        pub ending: Option<Reason>,
        /// The next ones do not end until `end`.
        pub hold: bool,
        /// The processes whose window was put in front again.
        pub brought: Vec<u32>,
        waiting: Option<(Followed, Teller, Ending)>,
    }

    impl FakePrinters {
        pub fn tell(&self, percent: u8) {
            self.waiting.as_ref().unwrap().0.tell(percent);
        }

        pub fn say(&self, news: News) {
            let (_, teller, _) = self.waiting.as_ref().unwrap();
            teller.unbounded_send(news).unwrap();
        }

        pub fn is_cancelled(&self) -> bool {
            self.waiting.as_ref().unwrap().0.is_cancelled()
        }

        pub fn end(&mut self, result: Result<(), Reason>) {
            let _ = self.waiting.take().unwrap().2.send(result);
        }
    }

    struct Shared(Arc<Mutex<FakePrinters>>);

    fn now<T>(result: Result<T, Reason>) -> Answer<T> {
        let (sender, answer) = oneshot::channel();
        let _ = sender.send(result);
        answer
    }

    impl Printers for Shared {
        fn list(&self) -> Answer<Vec<Printer>> {
            let names = self.0.lock().unwrap().names.clone();
            now(names.map(|names| {
                let all = names.into_iter().enumerate();
                all.map(|(place, name)| Printer {
                    name: name.to_owned(),
                    is_default: place == 1,
                })
                .collect()
            }))
        }

        fn describe(&self, _: String) -> Answer<Details> {
            let printers = self.0.lock().unwrap();
            if printers.is_deaf {
                return now(Err(Reason::Gone));
            }
            let [width, height] = SOME_PAGE.paper;
            let lying = Page {
                paper: [height, width],
                printable: [0, 0, height, width],
                ..SOME_PAGE
            };
            now(Ok(Details {
                pages: [SOME_PAGE, lying],
                trouble: printers.trouble,
            }))
        }

        fn bring_forward(&self, process: u32) {
            self.0.lock().unwrap().brought.push(process);
        }

        fn print(&self, order: Order, followed: Followed, news: Teller) -> Answer<()> {
            let mut printers = self.0.lock().unwrap();
            let Options {
                copies,
                is_landscape,
            } = order.options;
            let [width, height] = order.edit.size(order.picture.size);
            let paper = if is_landscape {
                "landscape"
            } else {
                "portrait"
            };
            let fit = if order.fit == Fit::Page {
                "fit"
            } else {
                "actual"
            };
            printers.printed.push(format!(
                "{}: {copies} {paper} {fit} {width}x{height} at {} {}",
                order.printer, order.density[0], order.title
            ));
            printers.edits.push(order.edit);
            if printers.hold {
                let (sender, answer) = oneshot::channel();
                printers.waiting = Some((followed, news, sender));
                return answer;
            }
            now(printers.ending.take().map_or(Ok(()), Err))
        }
    }

    pub fn use_fake_printers(cx: &mut App) -> Arc<Mutex<FakePrinters>> {
        let printers = Arc::new(Mutex::new(FakePrinters {
            names: Ok(vec!["Attic", "Study printer", "Zeta"]),
            trouble: None,
            is_deaf: false,
            printed: Vec::new(),
            edits: Vec::new(),
            ending: None,
            hold: false,
            brought: Vec::new(),
            waiting: None,
        }));
        cx.set_global(PrintTools(Arc::new(Shared(printers.clone()))));
        printers
    }
}
