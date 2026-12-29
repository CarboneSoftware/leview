//! Saving an image: its name, its folder, its format, its quality and its size, and all that can happen on the way
//! (FR-18). A video that was edited is saved with it too (FR-29, FR-30). Design: `save-image-*`, `image-editor-save-error`
//! and `video-editor-save*`.

use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures_channel::{mpsc as stream, oneshot};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Global, InteractiveElement,
    IntoElement, ParentElement, PathPromptOptions, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, px, text,
};
use leview_core::edit::EditDoc;
use leview_core::export_plan::{self, Because, Contents, ExportPlan, Lost, StreamKind, VideoEdit};
use leview_core::formats::FormatId;
use leview_core::ipc::{Attached, ExportMetadata, ImageInfo, Unseen};
use leview_core::limits::IMAGE_PIXELS;
use leview_core::picture::Size;
use leview_core::save::{
    self, BEST_QUALITY, Difference, ExportOptions, NameError, NoReplacement, Notice, OUTPUTS,
    QUALITY, Sides,
};
use leview_core::text::{cleaned_to, steady};
use leview_core::{Error, ErrorKind, trace};
use leview_win::file::FileId;
use leview_win::locale::Regional;
use leview_win::save_file::Place;

use crate::app::Underway;
use crate::i18n::{Texts, t, t_with, t_with_all};
use crate::info::rows::name_of_tag;
use crate::info::source::{Languages, language_of};
use crate::numbers::mark;
use crate::opening::received;
use crate::player::time;
use crate::preferences::sandbox;
use crate::saving::{Exporter, Film, Followed, Follower, Order, Saved, Saver, Target, follow};
use crate::ui::button::{Button, IconButton};
use crate::ui::choice::Segments;
use crate::ui::dialog::Dialog;
use crate::ui::icon::{Icon, icon};
use crate::ui::number_field::{NumberEvent, NumberField};
use crate::ui::progress::ProgressBar;
use crate::ui::slider::Slider;
use crate::ui::text_field::{FieldEvent, TextField};
use crate::ui::tokens::{CAPTION, StyledText, Theme, space};
use crate::viewer::file_error::file_name;
use crate::viewer::image::{ImageSource, LOADING_DELAY};
use crate::workers::{Frames, Opened, Pending, Picture, Pixels, Whole};

const WIDTH: f32 = 600.0;
/// That of a video, which has less to choose.
const FILM_WIDTH: f32 = 560.0;
/// The most of the title of a track that is written.
const TITLE_LETTERS: usize = 60;
const SIDE_WIDTH: f32 = 132.0;
const HINT_ICON: f32 = 20.0;
/// The size of a file is not worked out until the user stops changing it.
const REST: Duration = Duration::from_millis(250);

/// Each format, with its identifier in the group.
const FORMATS: [(&str, FormatId); 5] = [
    ("save-jpeg", OUTPUTS[0]),
    ("save-png", OUTPUTS[1]),
    ("save-webp", OUTPUTS[2]),
    ("save-tiff", OUTPUTS[3]),
    ("save-bmp", OUTPUTS[4]),
];

/// Those of a frame of a video.
const FRAME_FORMATS: [(&str, FormatId); 2] = [FORMATS[1], FORMATS[0]];

/// Who saves the images of the program.
pub struct SaveTools(pub Arc<dyn Saver>);

impl Global for SaveTools {}

impl SaveTools {
    pub fn windows() -> Self {
        // Without a program there is no process, and that is told as any other failure of one.
        let program = std::env::current_exe().unwrap_or_default();
        Self(Arc::new(Exporter::new(program, sandbox())))
    }
}

/// Before the program says otherwise, nothing is written.
impl Default for SaveTools {
    fn default() -> Self {
        Self(Arc::new(Nobody))
    }
}

struct Nobody;

impl Saver for Nobody {
    fn regional(&self) -> Pending<Regional> {
        oneshot::channel().1
    }

    fn look(&self, _: PathBuf) -> Pending<Option<FileId>> {
        oneshot::channel().1
    }

    fn estimate(&self, _: Order) -> Pending<u64> {
        oneshot::channel().1
    }

    fn save(&self, _: Order, _: Target, _: Followed) -> Pending<Saved> {
        oneshot::channel().1
    }

    fn save_beside(&self, _: Order, _: PathBuf, _: String) -> Pending<PathBuf> {
        oneshot::channel().1
    }

    fn contents(&self, _: PathBuf) -> Pending<Contents> {
        oneshot::channel().1
    }

    fn key_before(&self, _: PathBuf, _: Arc<Contents>, _: u64) -> Pending<u64> {
        oneshot::channel().1
    }

    fn save_film(&self, _: Film, _: Target, _: Followed) -> Pending<Saved> {
        oneshot::channel().1
    }
}

/// What is saved.
pub struct Subject {
    /// The original.
    pub path: PathBuf,
    /// Which file it was when it was opened.
    pub file: FileId,
    pub info: ImageInfo,
    /// The size of the picture now.
    pub size: Size,
    /// What the user has done to it, if it was opened to be edited.
    pub edited: Option<Edited>,
    /// It is a frame of a video, which is the original and is never replaced.
    pub taken: Option<Taken>,
    /// It is a video or a song, and nothing of what is said of an image is true of it.
    pub film: Option<Reel>,
    /// The number of the frame on screen, if it moves.
    pub frame: Option<u32>,
    /// Who has it open.
    pub images: Arc<dyn ImageSource>,
}

/// An image with edits. Its pixels are already here.
#[derive(Clone)]
pub struct Edited {
    pub picture: Arc<Picture>,
    pub doc: EditDoc,
}

/// A frame of a video, with its own size.
#[derive(Clone)]
pub struct Taken {
    pub picture: Arc<Picture>,
    /// The one that is suggested for its file, without extension.
    pub name: String,
}

/// A video or a song with what was done to it.
pub struct Reel {
    pub plan: ExportPlan,
    pub edit: VideoEdit,
    /// The names of those of its tracks.
    pub languages: Languages,
    pub is_song: bool,
    /// Ends what plays the original, which has it open, so that it can be replaced.
    pub let_go: Rc<dyn Fn(&mut App)>,
}

impl Reel {
    /// What is said of a video, or of a song.
    fn key(&self, of_video: &'static str, of_song: &'static str) -> &'static str {
        if self.is_song { of_song } else { of_video }
    }
}

impl Subject {
    /// `file` is the video of that path.
    pub fn of_frame(path: PathBuf, file: FileId, taken: Taken) -> Self {
        Self {
            taken: Some(taken.clone()),
            ..Self::without_image(path, file, taken.picture.size)
        }
    }

    /// `file` is the video or the song of that path, as it was when it began to be edited.
    pub fn of_film(path: PathBuf, file: FileId, film: Reel) -> Self {
        Self {
            film: Some(film),
            ..Self::without_image(path, file, [1, 1])
        }
    }

    /// Nobody has it open as an image.
    fn without_image(path: PathBuf, file: FileId, size: Size) -> Self {
        Self {
            path,
            file,
            info: ImageInfo {
                format: FormatId::Png,
                width: size[0],
                height: size[1],
                bit_depth: 8,
                pixel_bits: 24,
                has_alpha: false,
                pages: 1,
                animated: false,
                unseen: Vec::new(),
                attached: Vec::new(),
                density: None,
                rendered: size,
            },
            size,
            edited: None,
            taken: None,
            film: None,
            frame: None,
            images: Arc::new(NoImages),
        }
    }
}

/// A frame of a video has its pixels already, and nothing goes with them.
struct NoImages;

impl ImageSource for NoImages {
    fn open(&self, _: PathBuf, _: Size) -> Pending<Opened> {
        oneshot::channel().1
    }

    fn render(&self, _: [u32; 4], _: Size) -> Pending<Pixels> {
        oneshot::channel().1
    }

    fn prefetch(&self, _: Vec<PathBuf>, _: Size) {}

    fn animate(&self, _: Size) -> Frames {
        stream::unbounded().1
    }

    fn whole(&self) -> Pending<Whole> {
        oneshot::channel().1
    }

    fn picture(&self, _: Option<u32>) -> Pending<Picture> {
        oneshot::channel().1
    }

    fn export_metadata(&self, _: Size, _: bool) -> Pending<ExportMetadata> {
        let (sender, metadata) = oneshot::channel();
        let _ = sender.send(Ok(ExportMetadata::default()));
        metadata
    }

    fn close(&self) {}
}

pub enum SaveEvent {
    /// The user has left without saving.
    Closed,
    /// The user has cancelled the save of a video, of which nothing is left.
    Cancelled,
    Saved {
        path: PathBuf,
        is_copy: bool,
        /// The file that was there before, if it could not be deleted.
        leftover: Option<PathBuf>,
        /// It may still have a small copy of what is hidden.
        is_exposed: bool,
        /// The user had cancelled it to close the window, but the file was already in its place.
        is_too_late: bool,
    },
    /// The save has ended, and the user wanted the window to close.
    CloseWindow,
}

impl EventEmitter<SaveEvent> for SaveDialog {}

/// How large the file would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estimate {
    Pending,
    Known(u64),
    Unknown,
}

enum Stage {
    /// The user is choosing.
    Form,
    /// It is being looked at whether the name is free, or which file the original is now.
    Looking,
    /// There is another file with that name.
    AskOverwrite(Target),
    /// `has_changed` if the original is not the file that was opened any more.
    AskReplace {
        target: Target,
        has_changed: bool,
    },
    Saving {
        follower: Follower,
        target: Target,
        percent: u8,
        /// The user is being asked whether to wait.
        is_asking: bool,
        /// The window closes when it ends.
        is_leaving: bool,
    },
    Failed {
        kind: ErrorKind,
        target: Target,
    },
    /// The video is not the one that the user has cut any more.
    Changed,
    /// Neither the file that was there nor the new one has its name.
    Aside {
        target: Target,
        old: PathBuf,
        new: PathBuf,
        /// Without it, nobody could look at how they are.
        is_certain: bool,
    },
}

type Known = Result<Arc<Picture>, Error>;

pub struct SaveDialog {
    subject: Subject,
    /// That of the whole dialog, whatever it says.
    focus: FocusHandle,
    name: Entity<TextField>,
    /// The user has written it, so it does not follow the other options any more.
    is_own_name: bool,
    /// It has turned out to be that of the original.
    is_original_name: bool,
    folder: PathBuf,
    folder_field: Entity<TextField>,
    format: FormatId,
    /// The user has chosen it.
    is_own_format: bool,
    quality: u8,
    sides: Sides,
    width: Entity<NumberField>,
    height: Entity<NumberField>,
    regional: Option<Regional>,
    /// The pixels, once they are there.
    picture: Option<Known>,
    /// What goes with them, once it is known. Nothing in it if it cannot be.
    metadata: Option<ExportMetadata>,
    /// It cannot be asked for any more, and the user has been told that some of it is lost.
    is_metadata_lost: bool,
    /// They take long enough to say so.
    is_slow: bool,
    /// Who waits for them.
    waiting: Vec<oneshot::Sender<Known>>,
    estimate: Estimate,
    estimating: Option<Task<()>>,
    stage: Stage,
    _events: [Subscription; 4],
}

impl SaveDialog {
    /// Opens with the picture as it is, ready to be saved as a copy.
    pub fn new(subject: Subject, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let folder = subject.path.parent().unwrap_or(&subject.path).to_owned();
        let format = save::first_format(subject.info.format, subject.info.has_alpha);
        let [width, height] = subject.size;
        let unit = t(cx, "save-pixels");
        let most = save::longest_side(FormatId::Jpeg);
        let name = TextField::new("save-name", "save-name", "", window, cx);
        let folder_field = TextField::new(
            "save-folder",
            "save-folder",
            &steady(&folder.to_string_lossy()),
            window,
            cx,
        );
        let mut side =
            |id, number| NumberField::new(id, id, number, most, unit.clone(), window, cx);
        let (width, height) = (side("save-width", width), side("save-height", height));
        let events = [
            cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
                FieldEvent::Changed => {
                    this.is_own_name = true;
                    this.is_original_name = false;
                    cx.notify();
                }
                FieldEvent::Entered => this.save_copy(window, cx),
                FieldEvent::Done | FieldEvent::Cancelled => {}
            }),
            cx.subscribe_in(
                &folder_field,
                window,
                |this, field, event, window, cx| match event {
                    FieldEvent::Changed => {
                        this.folder = PathBuf::from(field.read(cx).text().trim());
                        this.is_original_name = false;
                        cx.notify();
                    }
                    FieldEvent::Entered => this.save_copy(window, cx),
                    FieldEvent::Done | FieldEvent::Cancelled => {}
                },
            ),
            cx.subscribe_in(&width, window, |this, _, event, window, cx| match event {
                NumberEvent::Changed(number) => {
                    this.sides.set_width(*number);
                    this.follow_sides(cx);
                }
                NumberEvent::Entered => this.save_copy(window, cx),
                NumberEvent::Begun | NumberEvent::Done => {}
            }),
            cx.subscribe_in(&height, window, |this, _, event, window, cx| match event {
                NumberEvent::Changed(number) => {
                    this.sides.set_height(*number);
                    this.follow_sides(cx);
                }
                NumberEvent::Entered => this.save_copy(window, cx),
                NumberEvent::Begun | NumberEvent::Done => {}
            }),
        ];
        cx.on_release(|this, cx| {
            // Freeing the pixels of a large image is too long for the UI thread.
            let taken = this.subject.taken.take();
            let pixels = (this.picture.take(), this.subject.edited.take(), taken);
            cx.background_spawn(async move { drop(pixels) }).detach();
        })
        .detach();
        let mut this = Self {
            focus: cx.focus_handle(),
            name,
            is_own_name: false,
            is_original_name: false,
            folder,
            folder_field,
            format,
            is_own_format: false,
            quality: QUALITY,
            sides: Sides::new(subject.size),
            width,
            height,
            regional: None,
            picture: None,
            metadata: None,
            is_metadata_lost: false,
            is_slow: false,
            waiting: Vec::new(),
            estimate: Estimate::Unknown,
            estimating: None,
            stage: Stage::Form,
            _events: events,
            subject,
        };
        this.load(cx);
        this.follow_options(cx);
        this.go_to_name(window, cx);
        this
    }

    /// That of the whole dialog.
    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Asks for the pixels.
    fn load_picture(&self, cx: &mut Context<Self>) {
        let picture = self.subject.images.picture(self.subject.frame);
        cx.spawn(async move |this, cx| {
            let picture = received(picture.await).map(Arc::new);
            if let Err(error) = &picture {
                trace::failure("picture_failed", error);
            }
            let _ = this.update(cx, |this, cx| {
                for waiting in this.waiting.drain(..) {
                    // It may not need it any more.
                    let _ = waiting.send(picture.clone());
                }
                // Until now it was that of the first picture of the file.
                let has_alpha = picture.as_ref().ok().map(|picture| picture.has_alpha);
                this.picture = Some(picture);
                if let Some(has_alpha) = has_alpha
                    && has_alpha != this.subject.info.has_alpha
                {
                    this.subject.info.has_alpha = has_alpha;
                    if !this.is_own_format {
                        this.format = save::first_format(this.subject.info.format, has_alpha);
                        this.follow_options(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether something of the picture is hidden.
    fn hides(&self) -> bool {
        let edited = self.subject.edited.as_ref();
        edited.is_some_and(|edited| edited.doc.hides())
    }

    /// Asks for what has to be known only once.
    fn load(&mut self, cx: &mut Context<Self>) {
        // All that has to be known of a video is in its plan.
        if self.subject.film.is_some() {
            return;
        }
        let edited = self.subject.edited.as_ref().map(|edited| &edited.picture);
        let taken = self.subject.taken.as_ref().map(|taken| &taken.picture);
        match edited.or(taken) {
            Some(picture) => self.picture = Some(Ok(picture.clone())),
            None => self.load_picture(cx),
        }
        // Its size hardly changes with that of the picture, so what is lost is known from now on.
        let images = &self.subject.images;
        let metadata = images.export_metadata(self.subject.size, self.hides());
        cx.spawn(async move |this, cx| {
            let metadata = received(metadata.await);
            let _ = this.update(cx, |this, cx| match metadata {
                Ok(metadata) => {
                    this.metadata = Some(metadata);
                    cx.notify();
                }
                Err(error) => this.lose_metadata(&error, cx),
            });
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

    /// The pixels, now or when they arrive.
    fn picture(&mut self) -> Pending<Arc<Picture>> {
        let (sender, pending) = oneshot::channel();
        match &self.picture {
            Some(known) => {
                let _ = sender.send(known.clone());
            }
            None => self.waiting.push(sender),
        }
        pending
    }

    /// Nobody knows what is lost, so it is said that something is.
    fn lose_metadata(&mut self, error: &Error, cx: &mut Context<Self>) {
        trace::failure("metadata_failed", error);
        self.is_metadata_lost = true;
        self.metadata = Some(ExportMetadata {
            is_partial: true,
            ..ExportMetadata::default()
        });
        cx.notify();
    }

    /// Where what goes with the picture comes from. The edits have to be saved also when the original is gone or is another
    /// file, and nobody can read it again.
    fn carried(&self, options: &ExportOptions) -> Carried {
        let is_edited = self.subject.edited.is_some();
        let known = self.metadata.as_ref().filter(|_| is_edited).cloned();
        match known {
            Some(known) if self.is_metadata_lost => Carried::Known(known),
            // With another size, some of it is not true.
            known => Carried::Asked(
                known.filter(|_| options.size() == self.subject.size),
                is_edited,
            ),
        }
    }

    /// What was done to the picture. Nothing if it was only opened.
    fn edit(&self) -> EditDoc {
        let edited = self.subject.edited.as_ref();
        edited.map_or_else(EditDoc::default, |edited| edited.doc.clone())
    }

    /// Whether everything that the user has to be told before saving is known.
    fn is_ready(&self) -> bool {
        self.subject.film.is_some() || self.picture.is_some() && self.metadata.is_some()
    }

    /// Whether the options make sense. A video has none.
    fn has_options(&self) -> bool {
        self.subject.film.is_some() || self.options().is_some()
    }

    fn can_replace(&self) -> bool {
        match &self.subject.film {
            Some(film) => film.plan.replacement.is_ok(),
            None => save::check_replacement(&self.subject.info, self.format).is_ok(),
        }
    }

    fn is_busy(&self) -> bool {
        !matches!(self.stage, Stage::Form)
    }

    /// How it would be saved now. Nothing while its size makes no sense.
    fn options(&self) -> Option<ExportOptions> {
        let [width, height] = self
            .sides
            .size()
            .filter(|size| save::fits(self.format, *size))?;
        Some(ExportOptions {
            format: self.format,
            quality: self.quality,
            width,
            height,
        })
    }

    fn extension(&self) -> String {
        if let Some(film) = &self.subject.film {
            return film.plan.extension.clone();
        }
        let original = self.subject.path.extension().unwrap_or_default();
        save::extension(self.format, &original.to_string_lossy()).to_owned()
    }

    fn check_name(&self, cx: &App) -> Result<(), &'static str> {
        if self.is_original_name {
            return Err("save-name-original");
        }
        save::check_name(self.name.read(cx).text(), &self.extension()).map_err(
            |error| match error {
                NameError::Empty => "save-name-empty",
                NameError::Letter => "save-name-letters",
                NameError::Device => "save-name-device",
                NameError::TooLong => "save-name-long",
            },
        )
    }

    /// Whether everything that the user has written makes sense.
    fn is_right(&self, cx: &App) -> bool {
        self.is_ready()
            && self.check_name(cx).is_ok()
            && self.folder.is_absolute()
            && self.has_options()
    }

    fn go_to_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| {
            window.focus(name.focus(), cx);
            name.select_all(cx);
        });
    }

    /// Something else is on screen, and it takes the keys.
    fn go_to(&mut self, stage: Stage, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = stage;
        let is_form = matches!(self.stage, Stage::Form);
        self.enable_fields(is_form, cx);
        if is_form {
            if self.estimate == Estimate::Pending {
                self.estimate_soon(cx);
            }
            self.go_to_name(window, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn enable_fields(&self, enabled: bool, cx: &mut Context<Self>) {
        for field in [&self.name, &self.folder_field] {
            field.update(cx, |field, cx| field.disable(!enabled, cx));
        }
        for field in [&self.width, &self.height] {
            field.update(cx, |field, cx| field.disable(!enabled, cx));
        }
    }

    /// What depends on the options changes with them: the name, if it is not of the user, and the size of the file.
    fn follow_options(&mut self, cx: &mut Context<Self>) {
        let extension = self.extension();
        if let Some(taken) = self.subject.taken.as_ref().filter(|_| !self.is_own_name) {
            self.name.update(cx, |field, cx| field.set(&taken.name, cx));
        } else if !self.is_own_name {
            let saved = self.sides.size().unwrap_or(self.subject.size);
            let difference =
                Difference::new(self.subject.edited.is_some(), self.subject.size, saved);
            let film = self.subject.film.as_ref();
            let mark = match difference {
                _ if film.is_some_and(|film| film.edit.is_trimmed()) => t(cx, "film-mark-trimmed"),
                _ if film.is_some() => t(cx, "film-mark-edited"),
                Difference::Edited => t(cx, "save-mark-edited"),
                Difference::Resized(width) => width.to_string().into(),
                Difference::Nothing => t(cx, "save-mark-copy"),
            };
            let original = self.subject.path.file_stem().unwrap_or_default();
            let original = steady(&original.to_string_lossy());
            let name = save::suggested_name(&original, &mark, &extension);
            self.name.update(cx, |field, cx| field.set(&name, cx));
        }
        self.is_original_name = false;
        self.name.update(cx, |field, cx| {
            field.set_suffix(format!(".{extension}"), cx);
        });
        self.estimate_soon(cx);
        cx.notify();
    }

    /// Each side shows what it is now, which may have changed with the other one.
    fn follow_sides(&mut self, cx: &mut Context<Self>) {
        let (width, height) = (self.sides.width(), self.sides.height());
        self.width.update(cx, |field, cx| field.set(width, cx));
        self.height.update(cx, |field, cx| field.set(height, cx));
        self.follow_options(cx);
    }

    /// Works out how large the file would be, by encoding it, once the user stops.
    fn estimate_soon(&mut self, cx: &mut Context<Self>) {
        self.estimating = None;
        let options = self
            .options()
            .filter(|options| save::has_quality(options.format));
        let Some(options) = options else {
            self.estimate = Estimate::Unknown;
            return;
        };
        self.estimate = Estimate::Pending;
        let picture = self.picture();
        let images = self.subject.images.clone();
        let edit = self.edit();
        let carried = self.carried(&options);
        let saver = cx.global::<SaveTools>().0.clone();
        self.estimating = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let size = async {
                let order = order(picture, edit, carried, &*images, options).await?;
                Ok(received(saver.estimate(order).await)?)
            };
            let estimate = match size.await {
                Ok(bytes) => Estimate::Known(bytes),
                Err(NoOrder::Metadata(error)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.lose_metadata(&error, cx);
                        this.estimate_soon(cx);
                    });
                    return;
                }
                Err(NoOrder::Other(error)) => {
                    trace::failure("estimate_failed", &error);
                    Estimate::Unknown
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.estimate = estimate;
                cx.notify();
            });
        }));
    }

    /// Those that can be chosen.
    fn formats(&self) -> &'static [(&'static str, FormatId)] {
        match self.subject.taken {
            Some(_) => &FRAME_FORMATS,
            None => &FORMATS,
        }
    }

    fn choose_format(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some((_, format)) = self.formats().get(place).filter(|_| !self.is_busy()) {
            self.format = *format;
            self.is_own_format = true;
            self.follow_options(cx);
        }
    }

    fn choose_quality(&mut self, quality: f64, cx: &mut Context<Self>) {
        let quality = (quality.round() as u8).clamp(1, BEST_QUALITY);
        if quality != self.quality && !self.is_busy() {
            self.quality = quality;
            self.estimate_soon(cx);
            cx.notify();
        }
    }

    fn turn_lock(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_busy() {
            self.sides.lock(!self.sides.is_locked());
            self.follow_sides(cx);
        }
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    trace::failure("folder_dialog_failed", &error);
                    None
                }
                // Cancelled, or the window closed.
                Ok(Ok(None)) | Err(_) => None,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(folder) = folder.filter(|_| !this.is_busy()) {
                    let shown = steady(&folder.to_string_lossy());
                    this.folder_field
                        .update(cx, |field, cx| field.set(&shown, cx));
                    this.folder = folder;
                    this.is_original_name = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Saves a new file, after asking if there is another one with its name.
    fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || !self.is_right(cx) {
            return;
        }
        let name = format!("{}.{}", self.name.read(cx).text(), self.extension());
        let path = self.folder.join(name);
        let looking = cx.global::<SaveTools>().0.look(path.clone());
        self.go_to(Stage::Looking, window, cx);
        self.after(looking, window, cx, move |this, there, window, cx| {
            let target = |place| Target {
                path,
                place,
                original: Some(this.subject.file),
            };
            match there {
                Ok(None) => this.start(target(Place::Free), window, cx),
                Ok(Some(file)) if file.is_same_file(&this.subject.file) => {
                    this.refuse_name(window, cx);
                }
                Ok(Some(file)) => {
                    let stage = Stage::AskOverwrite(target(Place::Over(file)));
                    this.go_to(stage, window, cx);
                }
                Err(error) => this.fail(error, target(Place::Free), window, cx),
            }
        });
    }

    /// Asks before replacing the original, and says if it is not as it was.
    fn ask_to_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || !self.is_ready() || !self.can_replace() || !self.has_options() {
            return;
        }
        let path = self.subject.path.clone();
        let looking = cx.global::<SaveTools>().0.look(path.clone());
        self.go_to(Stage::Looking, window, cx);
        self.after(looking, window, cx, move |this, there, window, cx| {
            let known = this.subject.file;
            let target = |file| Target {
                path,
                place: Place::Over(file),
                original: None,
            };
            match there {
                // It would not be saved, so there is nothing to ask and the player goes on having it.
                Ok(Some(file)) if this.subject.film.is_some() && file != known => {
                    this.go_to(Stage::Changed, window, cx);
                }
                Ok(there) => {
                    let file = there.unwrap_or(known);
                    let stage = Stage::AskReplace {
                        target: target(file),
                        has_changed: file != known,
                    };
                    this.go_to(stage, window, cx);
                }
                Err(error) => this.fail(error, target(known), window, cx),
            }
        });
    }

    /// Goes on when the answer arrives.
    fn after<T: 'static>(
        &self,
        pending: Pending<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<T, Error>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let answer = received(pending.await);
            let _ = this.update_in(cx, |this, window, cx| then(this, answer, window, cx));
        })
        .detach();
    }

    fn refuse_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_original_name = true;
        self.go_to(Stage::Form, window, cx);
    }

    fn fail(&mut self, error: Error, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        trace::failure("save_refused", &error);
        let kind = error.kind;
        self.go_to(Stage::Failed { kind, target }, window, cx);
    }

    fn start(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let (follower, mut progress, followed) = follow();
        let Some(saving) = self.saving(&target, followed, cx) else {
            return self.go_to(Stage::Form, window, cx);
        };
        // Only one of them works at a time. It goes on after this, if it is still needed.
        self.estimating = None;
        let stage = Stage::Saving {
            follower,
            target: target.clone(),
            percent: 0,
            is_asking: false,
            is_leaving: false,
        };
        self.go_to(stage, window, cx);
        cx.spawn(async move |this, cx| {
            while let Ok(now) = progress.recv().await {
                let told = this.update(cx, |this, cx| {
                    if let Stage::Saving { percent, .. } = &mut this.stage {
                        *percent = now;
                        cx.notify();
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        // Even if the window closes, the program stays until nothing is left of a save that is cancelled.
        let underway = Underway::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let saved = match saved {
                    Ok(saved) => Ok(saved),
                    // The user has to know it first.
                    Err(NoOrder::Metadata(error)) => {
                        this.lose_metadata(&error, cx);
                        Ok(Saved::Cancelled)
                    }
                    Err(NoOrder::Other(error)) => Err(error),
                };
                this.ended(saved, target, window, cx);
            });
            drop(underway);
        })
        .detach();
    }

    /// The save itself. Nothing if its size makes no sense.
    fn saving(
        &mut self,
        target: &Target,
        followed: Followed,
        cx: &mut Context<Self>,
    ) -> Option<Work> {
        let saver = cx.global::<SaveTools>().0.clone();
        let target = target.clone();
        if let Some(reel) = &self.subject.film {
            let film = Film {
                file: self.subject.path.clone(),
                known: self.subject.file,
                plan: reel.plan.clone(),
            };
            if target.original.is_none() {
                let let_go = reel.let_go.clone();
                let_go(cx);
            }
            let saved = saver.save_film(film, target, followed);
            return Some(Box::pin(async { Ok(received(saved.await)?) }));
        }
        let options = self.options()?;
        let picture = self.picture();
        let images = self.subject.images.clone();
        let edit = self.edit();
        let carried = self.carried(&options);
        Some(Box::pin(async move {
            let order = order(picture, edit, carried, &*images, options).await?;
            Ok(received(saver.save(order, target, followed).await)?)
        }))
    }

    fn ended(
        &mut self,
        saved: Result<Saved, Error>,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_leaving = matches!(
            self.stage,
            Stage::Saving {
                is_leaving: true,
                ..
            }
        );
        // What happened to the files has to be told, whatever the user wanted.
        let is_news = |saved: &Saved| matches!(saved, Saved::Aside { .. } | Saved::Done { .. });
        if is_leaving && !saved.as_ref().is_ok_and(is_news) {
            return cx.emit(SaveEvent::CloseWindow);
        }
        let is_copy = target.original.is_some();
        match saved {
            Ok(Saved::Done {
                leftover,
                is_exposed,
            }) => cx.emit(SaveEvent::Saved {
                path: target.path,
                is_copy,
                leftover,
                is_exposed,
                is_too_late: is_leaving,
            }),
            Ok(Saved::Aside {
                old,
                new,
                is_certain,
            }) => {
                let stage = Stage::Aside {
                    target,
                    old,
                    new,
                    is_certain,
                };
                self.go_to(stage, window, cx);
            }
            // What was cut is not there any more.
            Ok(Saved::Taken(_)) if !is_copy && self.subject.film.is_some() => {
                self.go_to(Stage::Changed, window, cx);
            }
            // It has appeared, or changed, since the user was asked.
            Ok(Saved::Taken(file)) => {
                let target = Target {
                    place: Place::Over(file),
                    ..target
                };
                let stage = if is_copy {
                    Stage::AskOverwrite(target)
                } else {
                    Stage::AskReplace {
                        target,
                        has_changed: true,
                    }
                };
                self.go_to(stage, window, cx);
            }
            Ok(Saved::Changed) => self.go_to(Stage::Changed, window, cx),
            Ok(Saved::IsOriginal) => self.refuse_name(window, cx),
            Ok(Saved::Cancelled) if self.subject.film.is_some() => cx.emit(SaveEvent::Cancelled),
            Ok(Saved::Cancelled) => self.go_to(Stage::Form, window, cx),
            Err(error) => self.fail(error, target, window, cx),
        }
    }

    /// What Escape and Cancel do.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.stage {
            Stage::Form | Stage::Looking => cx.emit(SaveEvent::Closed),
            Stage::AskOverwrite(_) | Stage::AskReplace { .. } => {
                self.go_to(Stage::Form, window, cx);
            }
            Stage::Saving { is_asking, .. } if *is_asking => {
                *is_asking = false;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            // It has not ended yet: it says so.
            Stage::Saving { follower, .. } => follower.cancel(),
            Stage::Failed { .. } | Stage::Aside { .. } | Stage::Changed => {
                cx.emit(SaveEvent::Closed);
            }
        }
    }

    /// What Enter and the main button do.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Form => self.save_copy(window, cx),
            Stage::Looking => {}
            Stage::Aside { .. } | Stage::Changed => self.cancel(window, cx),
            Stage::AskOverwrite(target) | Stage::AskReplace { target, .. } => {
                let target = target.clone();
                self.start(target, window, cx);
            }
            // The main button of the question is to wait.
            Stage::Saving { is_asking, .. } => {
                if *is_asking {
                    self.cancel(window, cx);
                }
            }
            Stage::Failed { kind, target } => {
                let needs_folder = is_of_folder(*kind, target);
                self.go_to(Stage::Form, window, cx);
                if needs_folder {
                    self.choose_folder(window, cx);
                }
            }
        }
    }

    /// Whether a file is being written, or is about to be.
    pub fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Looking | Stage::Saving { .. })
    }

    /// Whether it says that something went wrong.
    pub fn has_failed(&self) -> bool {
        matches!(
            self.stage,
            Stage::Failed { .. } | Stage::Changed | Stage::Aside { .. }
        )
    }

    /// Whether the window can close. If not, the user is asked.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Stage::Saving {
            is_asking,
            is_leaving,
            ..
        } = &mut self.stage
        else {
            return true;
        };
        if !*is_leaving {
            *is_asking = true;
            window.focus(&self.focus, cx);
            cx.notify();
        }
        false
    }

    /// Cancels the save and closes the window once nothing is left of it.
    fn leave(&mut self, cx: &mut Context<Self>) {
        if let Stage::Saving {
            follower,
            is_asking,
            is_leaving,
            ..
        } = &mut self.stage
        {
            follower.cancel();
            (*is_asking, *is_leaving) = (false, true);
            cx.notify();
        }
    }
}

/// Whether another folder would solve it.
fn is_of_folder(kind: ErrorKind, target: &Target) -> bool {
    let is_copy = target.original.is_some();
    match kind {
        ErrorKind::DiskFull => true,
        ErrorKind::NoPermission | ErrorKind::NotFound => is_copy,
        _ => false,
    }
}

/// Where what goes with a picture comes from.
enum Carried {
    Known(ExportMetadata),
    /// The worker that has the image gives it. If it cannot, this is used, and whether the picture is edited.
    Asked(Option<ExportMetadata>, bool),
}

/// A save that goes on.
type Work = Pin<Box<dyn Future<Output = Result<Saved, NoOrder>>>>;

/// Why there is nothing to save.
enum NoOrder {
    /// The rest of an edited picture can be saved without it.
    Metadata(Error),
    Other(Error),
}

impl From<Error> for NoOrder {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

async fn order(
    picture: Pending<Arc<Picture>>,
    edit: EditDoc,
    carried: Carried,
    images: &dyn ImageSource,
    options: ExportOptions,
) -> Result<Order, NoOrder> {
    let picture = received(picture.await)?;
    let metadata = match carried {
        Carried::Known(metadata) => metadata,
        Carried::Asked(known, is_edited) => {
            let asked = received(images.export_metadata(options.size(), edit.hides()).await);
            match (asked, known) {
                (Ok(metadata), _) | (Err(_), Some(metadata)) => metadata,
                (Err(error), None) if is_edited => return Err(NoOrder::Metadata(error)),
                (Err(error), None) => return Err(error.into()),
            }
        }
    };
    Ok(Order {
        picture,
        edit,
        options,
        metadata,
    })
}

/// `D:`, or `\\server\folder`.
fn drive_of(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(drive)) => {
            let drive = steady(&drive.as_os_str().to_string_lossy());
            drive.trim_start_matches(r"\\?\").to_owned()
        }
        _ => String::new(),
    }
}

impl SaveDialog {
    fn on(
        cx: &mut Context<Self>,
        act: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |window, cx| {
            let _ = this.update(cx, |this, cx| act(this, window, cx));
        }
    }

    fn dialog(
        &self,
        title: SharedString,
        text: SharedString,
        accept: SharedString,
        cx: &mut Context<Self>,
    ) -> Dialog {
        Dialog::new(
            self.focus.clone(),
            title,
            text,
            accept,
            Self::on(cx, Self::accept),
            Self::on(cx, Self::cancel),
            cx,
        )
    }

    fn overwrite_question(&self, target: &Target, cx: &mut Context<Self>) -> Dialog {
        let name = file_name(&target.path).to_string();
        self.dialog(
            t(cx, "save-exists-title"),
            t_with(cx, "save-exists-text", "name", name),
            t(cx, "save-exists-accept"),
            cx,
        )
        .cancel(t(cx, "save-exists-other"))
        .danger()
    }

    fn replace_question(
        &self,
        target: &Target,
        has_changed: bool,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let name = file_name(&target.path).to_string();
        let text = match &self.subject.film {
            Some(Reel { edit, .. }) => match (edit.is_trimmed(), edit.mute) {
                (true, false) => "film-replace-cut",
                (true, true) => "film-replace-cut-sound",
                (false, true) => "film-replace-sound",
                (false, false) => "film-replace-turn",
            },
            None if self.subject.edited.is_some() => "save-replace-edited",
            None => "save-replace-text",
        };
        // What is lost goes with the rest of what is lost.
        let attached = self.subject.info.attached.iter().map(|lost| match lost {
            Attached::Video => "save-replace-video",
            Attached::Hdr => "save-replace-hdr",
            Attached::Depth => "save-replace-depth",
        });
        let tags = self.subject.film.as_ref().and_then(|film| {
            film.plan.notices.iter().find_map(|notice| match notice {
                export_plan::Notice::LostTags(_, tags) => {
                    let keys = ["film-replace-tags", "film-replace-tags-more"];
                    Some(lost_tags(keys, None, tags, cx).to_string())
                }
                _ => None,
            })
        });
        let changed = has_changed.then_some("save-replace-changed");
        let say = |key| t(cx, key).to_string();
        let parts: Vec<_> = [text]
            .into_iter()
            .chain(attached)
            .map(say)
            .chain(tags)
            .chain(changed.map(say))
            .collect();
        let text = parts.join(" ");
        self.dialog(
            t_with(cx, "save-replace-title", "name", name),
            text.into(),
            t(cx, "save-replace-accept"),
            cx,
        )
        .danger()
    }

    fn failure(&self, kind: ErrorKind, target: &Target, cx: &mut Context<Self>) -> Dialog {
        let is_copy = target.original.is_some();
        let name = || file_name(&target.path).to_string();
        let film = self.subject.film.as_ref();
        let text = match (kind, film) {
            (ErrorKind::TooLarge, Some(film)) => {
                Some(film.key("film-failed-memory", "film-song-failed-memory"))
            }
            (ErrorKind::Damaged, Some(film)) => {
                Some(film.key("film-failed-damaged", "film-song-failed-damaged"))
            }
            _ => None,
        };
        let text = text.map(|key| t(cx, key));
        let text = text.unwrap_or_else(|| match kind {
            ErrorKind::DiskFull => {
                t_with(cx, "save-failed-disk-full", "drive", drive_of(&target.path))
            }
            ErrorKind::NoPermission if is_copy => t(cx, "save-failed-no-permission"),
            ErrorKind::NoPermission => {
                t_with(cx, "save-failed-no-permission-original", "name", name())
            }
            ErrorKind::InUse => t_with(cx, "save-failed-in-use", "name", name()),
            ErrorKind::NotFound if is_copy => t(cx, "save-failed-not-found"),
            ErrorKind::TooLarge => t(cx, "save-failed-memory"),
            ErrorKind::Damaged => t(cx, "save-failed-changed"),
            ErrorKind::NotFound | ErrorKind::Unsupported | ErrorKind::Internal => {
                t(cx, "save-failed-unknown")
            }
        });
        let [stays, back] = if film.is_some() {
            ["film-failed-edits", "save-failed-editing"]
        } else if self.subject.edited.is_some() {
            ["save-failed-edits", "save-failed-editing"]
        } else {
            ["save-failed-original", "save-failed-close"]
        };
        let accept = if is_of_folder(kind, target) {
            "save-failed-folder"
        } else {
            "save-failed-again"
        };
        let dialog = self.dialog(self.failed_title(cx), text, t(cx, accept), cx);
        let dialog = dialog.cancel(t(cx, back));
        // Nobody would think that something has happened to the video.
        match self.subject.taken {
            Some(_) => dialog,
            None => dialog.more(t(cx, stays)),
        }
    }

    fn failed_title(&self, cx: &App) -> SharedString {
        let key = match &self.subject.film {
            Some(film) => film.key("film-failed-title", "film-song-failed-title"),
            None => "save-failed-title",
        };
        t(cx, key)
    }

    fn aside(
        &self,
        target: &Target,
        [old, new]: [&PathBuf; 2],
        is_certain: bool,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let text = match (&self.subject.film, is_certain) {
            (None, true) => "save-aside-text",
            (None, false) => "save-unsure-text",
            (Some(film), true) => film.key("film-aside-text", "film-song-aside-text"),
            (Some(film), false) => film.key("film-unsure-text", "film-song-unsure-text"),
        };
        let name = |path: &Path| file_name(path).to_string();
        let text = t_with_all(
            cx,
            text,
            [
                ("name", name(&target.path)),
                ("old", name(old)),
                ("new", name(new)),
            ],
        );
        self.dialog(self.failed_title(cx), text, t(cx, "save-failed-close"), cx)
            .only_accept()
    }

    /// Nothing that is done with it would be true.
    fn changed(&self, cx: &mut Context<Self>) -> Dialog {
        let film = self.subject.film.as_ref();
        let text = film.map_or("film-failed-changed", |film| {
            film.key("film-failed-changed", "film-song-failed-changed")
        });
        let (text, close) = (t(cx, text), t(cx, "save-failed-close"));
        self.dialog(self.failed_title(cx), text, close, cx)
            .only_accept()
    }

    fn closing_question(&self, target: &Target, cx: &mut Context<Self>) -> Dialog {
        let has_edits = self.subject.edited.is_some() || self.subject.film.is_some();
        let text = match (target.original.is_some(), has_edits) {
            (true, true) => "save-closing-edits",
            (true, false) => "save-closing-text",
            (false, true) => "save-closing-replace-edits",
            (false, false) => "save-closing-replace",
        };
        let leave = Self::on(cx, |this, _, cx| this.leave(cx));
        self.dialog(
            t(cx, "save-closing-title"),
            t(cx, text),
            t(cx, "save-closing-wait"),
            cx,
        )
        .only_accept()
        .aside(
            Button::new("save-leave", t(cx, "save-closing-cancel"))
                .on_click(move |_, window, cx| leave(window, cx)),
        )
    }

    /// The button that replaces the original.
    fn replace_button(&self, cx: &mut Context<Self>) -> Button {
        let replace = Self::on(cx, Self::ask_to_replace);
        let can_replace =
            !self.is_busy() && self.is_ready() && self.can_replace() && self.has_options();
        Button::new("save-replace", t(cx, "save-replace"))
            .disabled(!can_replace)
            .on_click(move |_, window, cx| replace(window, cx))
    }

    /// That of a video or a song: only its name and its folder, and what has to be known.
    fn film_form(&self, film: &Reel, cx: &mut Context<Self>) -> Dialog {
        let body = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(space::S16))
            .child(self.name_part(cx))
            .child(self.folder_part(cx));
        let notes = film_notices(film, cx).into_iter();
        let notes = notes.map(|note| note.flex_none().into_any_element());
        let replace = self.replace_button(cx);
        let title = t(cx, film.key("film-title", "film-song-title"));
        self.dialog(title, SharedString::default(), t(cx, "save-copy"), cx)
            .width(FILM_WIDTH)
            .waiting(self.is_busy() || !self.is_right(cx))
            .aside(replace)
            .form(body)
            .notes(t(cx, "save-notices"), notes.collect())
    }

    /// A video takes long, so there is nothing else on screen.
    fn film_progress(&self, target: &Target, percent: u8, cx: &mut Context<Self>) -> Dialog {
        let title = t(cx, "save-saving");
        let text_2 = Theme::of(cx).colours.text_2;
        let progress = div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(ProgressBar::new("save-progress", title.clone(), percent))
            .child(
                div()
                    .tabular()
                    .text_color(text_2)
                    .child(format!("{percent}%")),
            );
        self.dialog(title, file_name(&target.path), SharedString::default(), cx)
            .only_cancel()
            .content(progress)
    }

    fn form(&self, percent: Option<u8>, cx: &mut Context<Self>) -> Dialog {
        if let Some(film) = &self.subject.film {
            return self.film_form(film, cx);
        }
        let is_busy = self.is_busy();
        let is_frame = self.subject.taken.is_some();
        let replacement = save::check_replacement(&self.subject.info, self.format);
        let replace = self.replace_button(cx);
        let body = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(space::S16))
            .child(self.name_part(cx))
            .child(self.folder_part(cx))
            .child(self.format_part(cx))
            .when(save::has_quality(self.format), |body| {
                body.child(self.quality_part(cx))
            })
            // A frame has the size of its video (FR-31).
            .when(!is_frame, |body| body.child(self.sides_part(cx)));
        let mut notes = self.notices(cx);
        let replacement = replacement.err().filter(|_| !is_frame);
        notes.extend(replacement.map(|reason| no_replacement(reason, cx)));
        if self.is_slow && !self.is_ready() {
            let text = t(cx, "save-preparing");
            notes.push(hint("save-preparing", Icon::Info, text, cx));
        }
        let notes = notes.into_iter().map(|note| note.flex_none());
        let progress = percent.map(|percent| {
            let label = t(cx, "save-saving");
            div()
                .flex()
                .flex_col()
                .gap(px(space::S8))
                .child(div().child(text!(label.clone())))
                .child(ProgressBar::new("save-progress", label, percent))
        });
        let (title, accept) = if is_frame {
            ("frame-title", "frame-accept")
        } else {
            ("save-title", "save-copy")
        };
        self.dialog(t(cx, title), SharedString::default(), t(cx, accept), cx)
            .width(WIDTH)
            .waiting(is_busy || !self.is_right(cx))
            .when(!is_frame, |dialog| dialog.aside(replace))
            .form(body)
            .notes(
                t(cx, "save-notices"),
                notes.map(IntoElement::into_any_element).collect(),
            )
            .when_some(progress, Dialog::foot)
    }

    fn name_part(&self, cx: &App) -> impl IntoElement + use<> {
        part().child(self.name.clone()).children(
            self.check_name(cx)
                .err()
                .map(|key| mistake("save-name-error", t(cx, key), cx)),
        )
    }

    fn folder_part(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_wrong = !self.folder.is_absolute();
        let choose = Self::on(cx, Self::choose_folder);
        let change = Button::new("save-change-folder", t(cx, "save-change-folder"))
            .disabled(self.is_busy())
            .on_click(move |_, window, cx| choose(window, cx));
        part()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(space::S8))
                    .child(div().flex_1().min_w_0().child(self.folder_field.clone()))
                    .child(change),
            )
            .children(
                is_wrong.then(|| mistake("save-folder-error", t(cx, "save-folder-wrong"), cx)),
            )
    }

    fn format_part(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = t(cx, "save-format");
        let formats = self.formats().iter();
        let options = formats.map(|(id, format)| (*id, save::info_of(*format).name.into()));
        let options = options.collect();
        let mut formats = self.formats().iter();
        let chosen = formats.position(|(_, format)| *format == self.format);
        let this = cx.weak_entity();
        part().child(caption(label.clone(), cx)).child(
            Segments::new(
                "save-format",
                label,
                options,
                chosen.unwrap_or(0),
                move |place, _, cx| {
                    let _ = this.update(cx, |this, cx| this.choose_format(place, cx));
                },
            )
            .disabled(self.is_busy()),
        )
    }

    fn quality_part(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = t(cx, "save-quality");
        let quality: SharedString = self.quality.to_string().into();
        let size = match (self.estimate, &self.regional) {
            (Estimate::Known(bytes), Some(regional)) => {
                t_with(cx, "save-size", "size", regional.size(bytes))
            }
            (Estimate::Unknown, _) => t(cx, "save-size-unknown"),
            _ => t(cx, "save-size-pending"),
        };
        let this = cx.weak_entity();
        let rail = Slider::new(
            "save-quality",
            label.clone(),
            [self.quality.into(), BEST_QUALITY.into(), 1.0],
            quality.clone(),
            move |quality, _, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose_quality(quality, cx));
            },
        )
        .disabled(self.is_busy());
        let text = Theme::of(cx).colours.text;
        part()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(label, cx))
                    .child(div().tabular().child(quality)),
            )
            .child(rail)
            .child(
                caption(t(cx, "save-smaller"), cx)
                    .flex()
                    .justify_between()
                    .gap(px(space::S8))
                    .child(
                        div()
                            .id("save-size")
                            .debug_selector(|| "save-size".to_owned())
                            .role(Role::Status)
                            .accessibility_id("save-size")
                            .aria_label(size.clone())
                            .tabular()
                            .text_color(text)
                            .child(size),
                    )
                    .child(t(cx, "save-better")),
            )
    }

    fn sides_part(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_locked = self.sides.is_locked();
        let (label, image) = if is_locked {
            ("save-locked", Icon::Lock)
        } else {
            ("save-unlocked", Icon::Unlock)
        };
        let turn = Self::on(cx, Self::turn_lock);
        let lock = IconButton::new("save-lock", image, t(cx, label))
            .toggled(is_locked)
            .beside_field()
            .disabled(self.is_busy())
            .on_click(move |_, window, cx| turn(window, cx));
        let side =
            |field: &Entity<NumberField>| div().w(px(SIDE_WIDTH)).flex_none().child(field.clone());
        let is_other = self.sides.size() != Some(self.subject.size);
        let original = self.regional.as_ref().filter(|_| is_other).map(|regional| {
            let [width, height] = self.subject.size.map(|side| regional.whole(side.into()));
            let text = match self.subject.edited {
                Some(_) => "save-edited-size",
                None => "save-original-size",
            };
            let text = t_with_all(cx, text, [("width", width), ("height", height)]);
            caption(text, cx).tabular().pb(px(space::S8))
        });
        let wrong = self.options().is_none().then(|| {
            let whole = |number: u64| match &self.regional {
                Some(regional) => regional.whole(number),
                None => number.to_string(),
            };
            let side = whole(save::longest_side(self.format).into());
            let megapixels = whole(IMAGE_PIXELS / 1_000_000);
            let text = t_with_all(
                cx,
                "save-sides-wrong",
                [("side", side), ("megapixels", megapixels)],
            );
            mistake("save-sides-error", text, cx)
        });
        part()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(space::S8))
                    .child(side(&self.width))
                    .child(lock)
                    .child(side(&self.height))
                    .children(original),
            )
            .children(wrong)
    }

    /// What will not be as in the original.
    fn notices(&self, cx: &App) -> Vec<Div> {
        let (Some(options), Some(metadata)) = (self.options(), &self.metadata) else {
            return Vec::new();
        };
        let Subject { info, size, .. } = &self.subject;
        save::notices(info, info.has_alpha, *size, metadata, &options)
            .into_iter()
            .map(|notice| {
                let (id, text) = match notice {
                    Notice::OneFrame => ("save-one-frame", t(cx, "save-one-frame")),
                    Notice::OnePage => ("save-one-page", t(cx, "save-one-page")),
                    Notice::White(format) => {
                        let name = save::info_of(format).name;
                        ("save-white", t_with(cx, "save-white", "format", name))
                    }
                    Notice::FewerBits(bits) => (
                        "save-fewer-bits",
                        t_with(cx, "save-fewer-bits", "bits", bits),
                    ),
                    Notice::Stretched => ("save-stretched", t(cx, "save-stretched")),
                    Notice::Without(Attached::Video) => {
                        ("save-without-video", t(cx, "save-without-video"))
                    }
                    Notice::Without(Attached::Hdr) => {
                        ("save-without-hdr", t(cx, "save-without-hdr"))
                    }
                    Notice::Without(Attached::Depth) => {
                        ("save-without-depth", t(cx, "save-without-depth"))
                    }
                    Notice::NoMetadata(format) => {
                        let name = save::info_of(format).name;
                        let text = t_with(cx, "save-no-metadata", "format", name);
                        ("save-no-metadata", text)
                    }
                    Notice::LessMetadata => ("save-less-metadata", t(cx, "save-less-metadata")),
                };
                hint(id, Icon::Warning, text, cx)
            })
            .collect()
    }
}

pub(crate) fn part() -> Div {
    div().flex().flex_col().gap(px(space::S4))
}

pub(crate) fn caption(text: SharedString, cx: &App) -> Div {
    div()
        .text(CAPTION)
        .text_color(Theme::of(cx).colours.text_2)
        .child(text)
}

/// Why what is written over it cannot be.
pub(crate) fn mistake(id: &'static str, text: SharedString, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .role(Role::Alert)
        .accessibility_id(id)
        .aria_label(text.clone())
        .text(CAPTION)
        .text_color(Theme::of(cx).colours.danger_text)
        .child(text)
}

/// Something to know before saving.
pub(crate) fn hint(id: &'static str, image: Icon, text: SharedString, cx: &App) -> Div {
    let colours = Theme::of(cx).colours;
    let tone = if image == Icon::Warning {
        colours.warning
    } else {
        colours.text_2
    };
    div().child(
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .role(Role::Status)
            .accessibility_id(id)
            .aria_label(text.clone())
            .flex()
            .items_start()
            .gap(px(space::S8))
            .child(icon(image, HINT_ICON, tone))
            .child(div().min_w_0().child(text)),
    )
}

/// How many tags that are lost are said by their names.
const TAGS: usize = 4;

/// What the user has to know before saving a video or a song.
fn film_notices(film: &Reel, cx: &App) -> Vec<Div> {
    let time = |ms| time::precise(ms, film.edit.length_ms(), &mark(cx));
    let mut hints: Vec<_> = film
        .plan
        .notices
        .iter()
        .map(|notice| match notice {
            export_plan::Notice::StartsEarlier { at_ms, chosen_ms } => {
                let values = [("start", time(*at_ms)), ("chosen", time(*chosen_ms))];
                let text = t_with_all(cx, "film-earlier", values);
                hint("film-earlier", Icon::Info, text, cx)
            }
            export_plan::Notice::OtherFormat { to, from, because } => {
                let key = match because {
                    Because::Unwritable => "film-format-unwritable",
                    Because::Picture => "film-format-picture",
                    Because::Codec => film.key("film-format-codec", "film-song-format-codec"),
                };
                let names = [("to", *to), ("from", *from)];
                let names = names.map(|(key, format)| (key, save::info_of(format).name));
                let text = t_with_all(cx, key, names);
                hint("film-format", Icon::Warning, text, cx)
            }
            export_plan::Notice::OnlyCopy => {
                let text = t(cx, "film-only-copy");
                hint("film-format", Icon::Warning, text, cx)
            }
            export_plan::Notice::Compressed => {
                let text = t(cx, "film-compressed");
                hint("film-compressed", Icon::Warning, text, cx)
            }
            export_plan::Notice::SoundCompressed(format) => {
                let name = save::info_of(*format).name;
                let text = t_with(cx, "film-sound-compressed", "format", name);
                hint("film-sound-compressed", Icon::Warning, text, cx)
            }
            export_plan::Notice::Lost(lost) => {
                let names: Vec<_> = lost
                    .iter()
                    .map(|lost| name_of_lost(lost, &film.languages, cx))
                    .collect();
                let key = if lost.len() == 1 {
                    "film-lost-one"
                } else {
                    "film-lost-many"
                };
                let values = [
                    ("count", lost.len().to_string()),
                    ("tracks", names.join(", ")),
                ];
                let text = t_with_all(cx, key, values);
                hint("film-lost", Icon::Warning, text, cx)
            }
            export_plan::Notice::LostTags(format, tags) => {
                let keys = ["film-lost-tags", "film-lost-tags-more"];
                let text = lost_tags(keys, Some(*format), tags, cx);
                hint("film-lost-tags", Icon::Warning, text, cx)
            }
        })
        .collect();
    // The other reason is said with the format.
    if film.plan.replacement == Err(export_plan::NoReplacement::Lost) {
        let text = t(cx, "film-no-replace-lost");
        hints.push(hint("save-no-replace", Icon::Info, text, cx));
    }
    hints
}

/// Which tags are lost, as the panel of the information calls them. The second key is for more than those that are named.
fn lost_tags(
    [all, some]: [&'static str; 2],
    format: Option<FormatId>,
    tags: &[String],
    cx: &App,
) -> SharedString {
    let texts = cx.global::<Texts>();
    let names = tags.iter().take(TAGS);
    let names = names.filter_map(|tag| cleaned_to(&name_of_tag(tag, texts), TITLE_LETTERS));
    let names: Vec<_> = names.collect();
    let more = tags.len().saturating_sub(names.len());
    let format = format.map_or("", |format| save::info_of(format).name);
    let values = [
        ("format", format.to_owned()),
        ("tags", names.join(", ")),
        ("count", more.to_string()),
    ];
    t_with_all(cx, if more == 0 { all } else { some }, values)
}

/// `subtitles “English (forced)”`. Its texts come from the file.
fn name_of_lost(lost: &Lost, languages: &Languages, cx: &App) -> String {
    let kind = match lost.kind {
        StreamKind::Video => "film-lost-picture",
        StreamKind::Cover => "film-lost-cover",
        StreamKind::Audio => "film-lost-sound",
        StreamKind::Subtitle => "film-lost-subtitles",
        StreamKind::Attachment => "film-lost-file",
        StreamKind::Data => "film-lost-data",
    };
    let kind = t(cx, kind);
    let clean = |text: &String| cleaned_to(text, TITLE_LETTERS);
    let language = language_of(lost.language.as_ref(), languages, cx.global::<Texts>()).cloned();
    let language = language.or_else(|| lost.language.as_ref().and_then(clean));
    let title = lost.title.as_ref().and_then(clean);
    let name = match (language, title) {
        (Some(language), Some(title)) if !title.contains(&language) => {
            format!("{language} · {title}")
        }
        (Some(name), None) | (_, Some(name)) => name,
        (None, None) => return kind.into(),
    };
    let values = [("kind", kind.to_string()), ("name", name)];
    t_with_all(cx, "film-lost-named", values).into()
}

fn no_replacement(reason: NoReplacement, cx: &App) -> Div {
    let with = |key, format| t_with(cx, key, "format", save::info_of(format).name);
    let text = match reason {
        NoReplacement::Format(format) => with("save-no-replace-format", format),
        NoReplacement::Pages => t(cx, "save-no-replace-pages"),
        NoReplacement::Animation => t(cx, "save-no-replace-animation"),
        NoReplacement::Unseen(Unseen::Layers) => t(cx, "save-no-replace-layers"),
        NoReplacement::Unseen(Unseen::Channels) => t(cx, "save-no-replace-channels"),
        NoReplacement::Unseen(Unseen::Pictures) => t(cx, "save-no-replace-pictures"),
        NoReplacement::OtherFormat(format) => with("save-no-replace-other", format),
    };
    hint("save-no-replace", Icon::Info, text, cx)
}

impl Render for SaveDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.stage {
            Stage::Form | Stage::Looking => self.form(None, cx),
            Stage::AskOverwrite(target) => self.overwrite_question(target, cx),
            Stage::AskReplace {
                target,
                has_changed,
            } => self.replace_question(target, *has_changed, cx),
            Stage::Saving {
                target,
                is_asking: true,
                ..
            } => self.closing_question(target, cx),
            Stage::Saving {
                percent, target, ..
            } if self.subject.film.is_some() => self.film_progress(target, *percent, cx),
            Stage::Saving { percent, .. } => self.form(Some(*percent), cx),
            Stage::Failed { kind, target } => self.failure(*kind, target, cx),
            Stage::Changed => self.changed(cx),
            Stage::Aside {
                target,
                old,
                new,
                is_certain,
            } => self.aside(target, [old, new], *is_certain, cx),
        }
    }
}

/// Images that nobody saves, for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use crate::viewer::image::testing::now;

    use super::*;

    type Ending = oneshot::Sender<Result<Saved, Error>>;

    /// What was done, and what happens with it.
    #[derive(Default)]
    pub struct FakeSaver {
        /// In order: `a.jpg jpeg 90 40x30 free`, or `over` instead of `free`, and `replace` if it is the original.
        pub saved: Vec<String>,
        /// The edits of each save.
        pub edits: Vec<EditDoc>,
        /// The videos that were saved, which are in `saved` too: `a.mp4 film free`.
        pub films: Vec<Film>,
        /// What there is in every video. Without it, none can be read.
        pub contents: Option<Contents>,
        /// The points whose key picture was asked for. There is one each ten seconds.
        pub keys: Vec<u64>,
        /// The options of each size that was asked for.
        pub estimated: Vec<ExportOptions>,
        /// The files that are there, by their names.
        pub there: Vec<(&'static str, FileId)>,
        /// The answer about the next file, if a test holds it back.
        pub looking: Option<Pending<Option<FileId>>>,
        /// How the next save ends. If there is nothing, it is done.
        pub ending: Option<Result<Saved, ErrorKind>>,
        /// The saves do not end until `end`.
        pub hold: bool,
        waiting: Option<(Followed, Ending)>,
    }

    impl FakeSaver {
        pub fn tell(&self, percent: u8) {
            self.waiting.as_ref().unwrap().0.tell(percent);
        }

        pub fn is_cancelled(&self) -> bool {
            self.waiting.as_ref().unwrap().0.is_cancelled()
        }

        pub fn end(&mut self, saved: Saved) {
            let (_, ending) = self.waiting.take().unwrap();
            let _ = ending.send(Ok(saved));
        }
    }

    impl FakeSaver {
        /// Ends as the test has said, or waits for it.
        fn finish(&mut self, followed: Followed) -> Pending<Saved> {
            if self.hold {
                let (sender, pending) = oneshot::channel();
                self.waiting = Some((followed, sender));
                return pending;
            }
            let ending = self.ending.take().unwrap_or(Ok(Saved::DONE));
            now(ending.map_err(|kind| Error::new(kind, "a test")))
        }
    }

    fn place(target: &Target) -> &'static str {
        match (target.original, target.place) {
            (None, _) => "replace",
            (Some(_), Place::Free) => "free",
            (Some(_), Place::Over(_)) => "over",
        }
    }

    struct Shared(Arc<Mutex<FakeSaver>>);

    fn name(path: &Path) -> String {
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    impl Saver for Shared {
        fn regional(&self) -> Pending<Regional> {
            now(Ok(Regional::named("en-US")))
        }

        fn look(&self, path: PathBuf) -> Pending<Option<FileId>> {
            let mut saver = self.0.lock().unwrap();
            if let Some(looking) = saver.looking.take() {
                return looking;
            }
            let there = saver.there.iter().find(|(of, _)| *of == name(&path));
            now(Ok(there.map(|(_, file)| *file)))
        }

        fn estimate(&self, order: Order) -> Pending<u64> {
            let mut saver = self.0.lock().unwrap();
            saver.estimated.push(order.options);
            now(Ok(u64::from(order.options.quality) * 10_000))
        }

        fn save(&self, order: Order, target: Target, followed: Followed) -> Pending<Saved> {
            let mut saver = self.0.lock().unwrap();
            saver.edits.push(order.edit);
            let ExportOptions {
                format,
                quality,
                width,
                height,
            } = order.options;
            let format = save::info_of(format).name.to_lowercase();
            let place = place(&target);
            let name = name(&target.path);
            saver.saved.push(format!(
                "{name} {format} {quality} {width}x{height} {place}"
            ));
            saver.finish(followed)
        }

        fn save_beside(&self, order: Order, folder: PathBuf, name: String) -> Pending<PathBuf> {
            let mut saver = self.0.lock().unwrap();
            let [width, height] = order.options.size();
            saver.saved.push(format!("{name} {width}x{height} beside"));
            let path = folder.join(name).with_added_extension("png");
            let ending = saver.ending.take().unwrap_or(Ok(Saved::DONE));
            now(ending
                .map(|_| path)
                .map_err(|kind| Error::new(kind, "a test")))
        }

        fn contents(&self, _: PathBuf) -> Pending<Contents> {
            let contents = self.0.lock().unwrap().contents.clone();
            now(contents.ok_or_else(|| Error::new(ErrorKind::Damaged, "a test")))
        }

        fn key_before(&self, _: PathBuf, _: Arc<Contents>, at_us: u64) -> Pending<u64> {
            const EACH: u64 = 10_000_000;
            self.0.lock().unwrap().keys.push(at_us);
            now(Ok(at_us / EACH * EACH))
        }

        fn save_film(&self, film: Film, target: Target, followed: Followed) -> Pending<Saved> {
            let mut saver = self.0.lock().unwrap();
            let saved = format!("{} film {}", name(&target.path), place(&target));
            saver.saved.push(saved);
            saver.films.push(film);
            saver.finish(followed)
        }
    }

    pub fn use_fake_saver(cx: &mut App) -> Arc<Mutex<FakeSaver>> {
        let saver = Arc::<Mutex<FakeSaver>>::default();
        cx.set_global(SaveTools(Arc::new(Shared(saver.clone()))));
        saver
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_has_its_name() {
        for (path, drive) in [
            (r"D:\Photos\a.jpg", "D:"),
            (r"\\server\photos\a.jpg", r"\\server\photos"),
            (r"\\?\E:\a.jpg", "E:"),
        ] {
            assert_eq!(drive_of(Path::new(path)), drive);
        }
    }

    /// BR-04: what cannot be deleted beside the new picture is not only written in the trace.
    #[test]
    fn a_copy_that_stays_beside_the_picture_is_known() {
        let folder = leview_win::recycle::TrialFolder::new("save-exposed").unwrap();
        let path = folder.path().join("a.jpg");
        let beside = folder.path().join("a.jpg:copy");
        std::fs::write(&path, "new").unwrap();
        std::fs::write(&beside, "of the original").unwrap();
        let mut options = std::fs::OpenOptions::new();
        // Others can only read it.
        std::os::windows::fs::OpenOptionsExt::share_mode(options.read(true), 1);
        let held = options.open(&beside).unwrap();
        assert!(crate::saving::keeps_copies(&path));
        drop(held);
        assert!(!crate::saving::keeps_copies(&path));
        assert!(!std::fs::exists(beside).unwrap());
    }
}
