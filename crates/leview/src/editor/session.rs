//! What the user is doing to an image: each change is a step that can be undone (FR-11). It draws nothing.

use std::hash::{BuildHasher, RandomState};

use leview_core::edit::{
    Adjust, Affine, Crop, EditDoc, Figure, Geometry, Handle, History, Kind, LEAST_OPACITY,
    MOST_THICKNESS, Object, Pixelate, Points, Proportion, STRENGTHS, Shape, Stroke, TEXT_SIZES,
    Text, regular,
};
use leview_core::picture::Size;
use leview_image::compose::Shown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Crop,
    Rotate,
    Draw,
    Text,
    Shapes,
    Adjust,
    Pixelate,
}

impl Tool {
    /// Whether it puts something over the picture.
    pub fn has_objects(self) -> bool {
        matches!(
            self,
            Self::Draw | Self::Text | Self::Shapes | Self::Pixelate
        )
    }
}

/// What a drag or a held key goes on changing, which is a single step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Frame,
    Tilt,
    Brightness,
    Contrast,
    Saturation,
    /// What is being drawn.
    New,
    Move,
    Resize,
    Turn,
    Colour,
    Opacity,
    Thickness,
    Strength,
    LetterSize,
    /// A piece of a text that is written, with its number.
    Words(u32),
}

/// One thing of how an object looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Colour(u32),
    /// In percent.
    Opacity(u8),
    Thickness(u32),
    /// How large the blocks of an area are.
    Strength(u8),
    Solid(bool),
    Font(String),
    LetterSize(u32),
    Bold(bool),
    Italic(bool),
}

/// How the next objects will look.
#[derive(Clone, Debug)]
struct Styles {
    stroke: Stroke,
    shape: Shape,
    text: Text,
    pixelate: Pixelate,
}

impl Styles {
    fn new(picture: Size) -> Self {
        // In the design, 96 for a picture of 12 megapixels.
        let size = picture[0].max(picture[1]) / 42;
        Self {
            stroke: Stroke {
                points: Points::default(),
                colour: 0xFFD60A,
                opacity: 90,
                thickness: 9,
            },
            shape: Shape {
                figure: Figure::Rectangle,
                ends: [[0.0; 2]; 2],
                is_solid: false,
                colour: 0xE5383B,
                opacity: 100,
                thickness: 8,
            },
            text: Text {
                content: String::new(),
                font: "Segoe UI".to_owned(),
                size: size.clamp(12, TEXT_SIZES[1]),
                is_bold: false,
                is_italic: false,
                colour: 0xFFFFFF,
                width: None,
                extent: [0.0; 2],
            },
            pixelate: Pixelate {
                ends: [[0.0; 2]; 2],
                strength: 10,
                seed: 0,
            },
        }
    }
}

/// Changes how something looks, if it has that.
fn restyle(kind: &mut Kind, look: &Look) {
    match (kind, look) {
        (Kind::Stroke(Stroke { colour, .. }), Look::Colour(new))
        | (Kind::Shape(Shape { colour, .. }), Look::Colour(new))
        | (Kind::Text(Text { colour, .. }), Look::Colour(new)) => *colour = *new,
        (Kind::Stroke(Stroke { opacity, .. }), Look::Opacity(new))
        | (Kind::Shape(Shape { opacity, .. }), Look::Opacity(new)) => {
            *opacity = (*new).clamp(LEAST_OPACITY, 100);
        }
        (Kind::Stroke(Stroke { thickness, .. }), Look::Thickness(new))
        | (Kind::Shape(Shape { thickness, .. }), Look::Thickness(new)) => {
            *thickness = (*new).clamp(1, MOST_THICKNESS);
        }
        (Kind::Shape(shape), Look::Solid(new)) => shape.is_solid = *new,
        (Kind::Pixelate(pixelate), Look::Strength(new)) => {
            pixelate.strength = (*new).clamp(STRENGTHS[0], STRENGTHS[1]);
        }
        (Kind::Text(text), look) => match look {
            Look::Font(new) => text.font.clone_from(new),
            Look::LetterSize(new) => {
                text.resize((*new).clamp(TEXT_SIZES[0], TEXT_SIZES[1]));
            }
            Look::Bold(new) => text.is_bold = *new,
            Look::Italic(new) => text.is_italic = *new,
            _ => {}
        },
        _ => {}
    }
}

/// All that a step has.
#[derive(Clone, Debug, Default, PartialEq)]
struct Step {
    doc: EditDoc,
    /// The frame that the user has moved and has not applied yet.
    frame: Option<Crop>,
    proportion: Proportion,
    /// The last frame that was moved by hand. Each proportion is worked out from it, so that trying one after the other
    /// does not make it smaller and smaller.
    by_hand: Option<Crop>,
}

/// The tool with which an object is made.
fn tool_of(object: &Object) -> Tool {
    match object.kind {
        Kind::Stroke(_) => Tool::Draw,
        Kind::Text(_) => Tool::Text,
        Kind::Shape(_) => Tool::Shapes,
        Kind::Pixelate(_) => Tool::Pixelate,
    }
}

/// Where a distance goes, without what `affine` moves everything.
fn way(affine: &Affine, by: [f64; 2]) -> [f64; 2] {
    let turn = Affine {
        shift: [0.0; 2],
        ..*affine
    };
    turn.apply(by)
}

pub struct Session {
    picture: Size,
    history: History<Step, Part>,
    tool: Tool,
    /// The crop tool shows the whole picture and the frame. After applying it, it shows the result.
    is_framing: bool,
    /// The object that the user is changing.
    selected: Option<u32>,
    /// The number of the next object. None comes back.
    next: u32,
    styles: Styles,
}

impl Session {
    pub fn new(picture: Size) -> Self {
        Self {
            picture,
            history: History::new(Step::default()),
            tool: Tool::Crop,
            is_framing: true,
            selected: None,
            next: 1,
            styles: Styles::new(picture),
        }
    }

    /// It is known now what a text takes. Every step that has it learns it, and it is not a change.
    pub fn measured(&mut self, id: u32, of: &Text, extent: [f64; 2]) {
        self.history.amend(|step| {
            let mut objects = step.doc.objects.iter_mut();
            if let Some(Object {
                kind: Kind::Text(text),
                ..
            }) = objects.find(|object| object.id == id)
                && text == of
            {
                text.extent = extent;
            }
        });
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// Whether the user is choosing what to crop.
    pub fn is_framing(&self) -> bool {
        self.tool == Tool::Crop && self.is_framing
    }

    /// What is on screen.
    pub fn shown(&self) -> (EditDoc, Shown) {
        let mut doc = self.history.now().doc.clone();
        if self.is_framing() {
            // The crop is not seen, so another one is not another drawing.
            doc.geometry.set_crop(None);
            (doc, Shown::Whole)
        } else {
            (doc, Shown::Result)
        }
    }

    /// The size of what is on screen, at 100 %.
    pub fn shown_size(&self) -> Size {
        let (doc, shown) = self.shown();
        shown.of(&doc.geometry, self.picture).size
    }

    /// What would be saved now, with the frame as it is.
    pub fn edited(&self) -> EditDoc {
        let step = self.history.now();
        let mut doc = step.doc.clone();
        if let Some(frame) = step.frame {
            doc.geometry.set_crop(self.crop_of(&doc.geometry, frame));
        }
        doc
    }

    /// The size of what would be saved.
    pub fn size(&self) -> Size {
        self.edited().size(self.picture)
    }

    /// A frame around all that there is crops nothing.
    fn crop_of(&self, geometry: &Geometry, frame: Crop) -> Option<Crop> {
        let mut whole = *geometry;
        whole.set_crop(None);
        (whole.kept(self.picture) != frame).then_some(frame)
    }

    pub fn is_edited(&self) -> bool {
        self.edited() != EditDoc::default()
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) {
        if self.history.undo() {
            self.follow_step();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo() {
            self.follow_step();
        }
    }

    /// Shows what a step was about, once it is there again.
    fn follow_step(&mut self) {
        let step = self.history.now();
        if step.frame.is_some() {
            self.tool = Tool::Crop;
        }
        self.is_framing = step.frame.is_some() || !step.doc.geometry.has_crop();
        // What is not there any more cannot be selected.
        let is_there = |id: &u32| self.object(*id).is_some();
        self.selected = self
            .selected
            .filter(|id| self.tool.has_objects() && is_there(id));
    }

    /// What was being dragged has been let go of.
    pub fn settle(&mut self) {
        self.history.settle();
    }

    /// The same, if it was this.
    pub fn settle_part(&mut self, part: Part) {
        self.history.settle_part(&part);
    }

    fn change(&mut self, part: Option<Part>, act: impl FnOnce(&mut Step)) {
        let mut step = self.history.now().clone();
        act(&mut step);
        self.history.change(step, part);
    }

    pub fn choose(&mut self, tool: Tool) {
        // What the user has framed is what the user wants, also without the button.
        self.apply();
        self.settle();
        self.tool = tool;
        self.is_framing = true;
        self.selected = None;
    }

    pub fn objects(&self) -> &[Object] {
        &self.history.now().doc.objects
    }

    pub fn object(&self, id: u32) -> Option<&Object> {
        self.objects().iter().find(|object| object.id == id)
    }

    pub fn selected(&self) -> Option<&Object> {
        self.object(self.selected?)
    }

    /// Selects an object, whose tool is then the one in use, or none.
    pub fn select(&mut self, id: Option<u32>) {
        self.settle();
        let tool = id.and_then(|id| self.object(id)).map(tool_of);
        if let Some(tool) = tool.filter(|tool| *tool != self.tool) {
            self.choose(tool);
        }
        self.selected = id.filter(|_| tool.is_some());
    }

    /// Selects an object of the tool in use that has just appeared. What is going on with it goes on.
    pub fn hold(&mut self, id: u32) {
        self.selected = Some(id);
    }

    /// From the original to what is on screen, at 100 %.
    pub fn view(&self) -> Affine {
        let mut geometry = self.history.now().doc.geometry;
        if self.is_framing() {
            geometry.set_crop(None);
            Shown::Whole.of(&geometry, self.picture).affine
        } else {
            Shown::Result.of(&geometry, self.picture).affine
        }
    }

    /// What is highest at a point of what is on screen, or as near as `near`.
    pub fn object_at(&self, at: [f64; 2], near: f64) -> Option<u32> {
        let at = self.view().inverse().apply(at);
        let mut objects = self.objects().iter().rev();
        objects
            .find(|object| object.is_at(at, near))
            .map(|object| object.id)
    }

    /// A new object that begins at a point of what is on screen, upright for the user.
    fn upright(&mut self, kind: Kind, at: [f64; 2]) -> Object {
        let id = self.next;
        self.next += 1;
        let back = self.view().inverse();
        Object {
            id,
            placement: Affine {
                turn: back.turn,
                shift: back.apply(at),
            },
            kind,
        }
    }

    /// Puts an object in the place of the one with its number, or over all of them. A text without letters is taken away.
    pub fn put(&mut self, object: Object, part: Option<Part>) {
        let is_empty = matches!(&object.kind, Kind::Text(text) if text.content.is_empty());
        self.change(part, |step| {
            let objects = &mut step.doc.objects;
            let place = objects.iter().position(|other| other.id == object.id);
            match place {
                Some(place) if is_empty => {
                    objects.remove(place);
                }
                Some(place) => objects[place] = object,
                None if is_empty => {}
                None => objects.push(object),
            }
        });
    }

    /// Begins a stroke at a point of what is on screen.
    pub fn begin_stroke(&mut self, at: [f64; 2]) -> u32 {
        let mut stroke = self.styles.stroke.clone();
        stroke.points.follow([0.0; 2], 0.0);
        self.begin(Kind::Stroke(stroke), at)
    }

    /// Begins the shape that the user has chosen.
    pub fn begin_shape(&mut self, at: [f64; 2]) -> u32 {
        self.begin(Kind::Shape(self.styles.shape), at)
    }

    /// Begins an area that hides what is below it, with blocks that no other one has.
    pub fn begin_area(&mut self, at: [f64; 2]) -> u32 {
        let area = Pixelate {
            // Each state has other keys, which come from Windows.
            seed: RandomState::new().hash_one(self.next) as u32,
            ..self.styles.pixelate
        };
        self.begin(Kind::Pixelate(area), at)
    }

    fn begin(&mut self, kind: Kind, at: [f64; 2]) -> u32 {
        self.settle();
        self.selected = None;
        let object = self.upright(kind, at);
        let id = object.id;
        self.put(object, Some(Part::New));
        id
    }

    /// The pointer goes on to another point while the object is drawn. `near` is how far from the one before a point says
    /// something new. With `is_regular`, a shape is a square or goes in steps of 45° (FR-15/AC-4).
    pub fn draw_to(&mut self, id: u32, to: [f64; 2], near: f64, is_regular: bool) {
        let Some(mut object) = self.object(id).cloned() else {
            return;
        };
        let back = object.placement.then(&self.view()).inverse();
        match &mut object.kind {
            Kind::Stroke(stroke) => stroke.points.follow(back.apply(to), near),
            Kind::Shape(shape) => {
                let from = back.inverse().apply(shape.ends[0]);
                let to = if is_regular {
                    regular(shape.figure, from, to)
                } else {
                    to
                };
                shape.ends[1] = back.apply(to);
            }
            Kind::Pixelate(area) => {
                let from = back.inverse().apply(area.ends[0]);
                let to = if is_regular {
                    regular(Figure::Rectangle, from, to)
                } else {
                    to
                };
                area.ends[1] = back.apply(to);
            }
            Kind::Text(_) => {}
        }
        self.put(object, Some(Part::New));
    }

    /// A text without letters yet, whose first line has its middle at a point of what is on screen.
    pub fn new_text(&mut self, at: [f64; 2]) -> Object {
        let mut text = self.styles.text.clone();
        text.extent = text.empty_extent();
        let [across, down] = text.room();
        let corner = [across, down + f64::from(text.size) * 0.66];
        let at = [0, 1].map(|axis| at[axis] - corner[axis]);
        self.upright(Kind::Text(text), at)
    }

    /// An object as it was when it was taken, to be changed from there. Nothing if it has been taken away since then.
    fn taken(&self, start: &Object) -> Option<Object> {
        self.object(start.id).map(|_| start.clone())
    }

    /// Takes an object, which was `start` before, so far in what is on screen.
    pub fn move_object(&mut self, start: &Object, by: [f64; 2]) {
        let Some(mut object) = self.taken(start) else {
            return;
        };
        object.move_by(way(&self.view().inverse(), by));
        self.put(object, Some(Part::Move));
    }

    /// Pulls from a handle of an object, which was `start` before.
    pub fn pull_object(&mut self, start: &Object, handle: Handle, by: [f64; 2], is_regular: bool) {
        let Some(mut object) = self.taken(start) else {
            return;
        };
        let back = object.placement.then(&self.view()).inverse();
        object.pull(handle, way(&back, by), is_regular);
        self.put(object, Some(Part::Resize));
    }

    /// Takes one end of a line or of an arrow, which was `start` before, to a point of what is on screen.
    pub fn move_end(&mut self, start: &Object, end: usize, to: [f64; 2], is_regular: bool) {
        let Some(mut object) = self.taken(start) else {
            return;
        };
        let (Some(ends), Kind::Shape(shape)) = (object.ends(), &object.kind) else {
            return;
        };
        let view = self.view();
        let to = if is_regular {
            regular(shape.figure, view.apply(ends[1 - end.min(1)]), to)
        } else {
            to
        };
        object.move_end(end, view.inverse().apply(to));
        self.put(object, Some(Part::Resize));
    }

    /// Turns an object, which was `start` before, to the right of the user, in radians. With `is_regular`, it ends in one of
    /// the angles that go in steps of 15°.
    pub fn turn_object(&mut self, start: &Object, angle: f64, is_regular: bool) {
        const STEP: f64 = std::f64::consts::PI / 12.0;
        let Some(mut object) = self.taken(start) else {
            return;
        };
        let [[a, b], [c, d]] = object.placement.then(&self.view()).turn;
        let mut angle = angle;
        if is_regular {
            // How its first line is seen.
            let before = c.atan2(a);
            angle = ((before + angle) / STEP).round() * STEP - before;
        }
        // In a mirror, it is seen the other way round.
        object.turn(if a * d - b * c < 0.0 { -angle } else { angle });
        self.put(object, Some(Part::Turn));
    }

    pub fn delete_selected(&mut self) {
        let Some(id) = self.selected.take() else {
            return;
        };
        self.settle();
        self.change(None, |step| {
            step.doc.objects.retain(|object| object.id != id);
        });
    }

    fn place_of_selected(&self) -> Option<usize> {
        let id = self.selected?;
        self.objects().iter().position(|object| object.id == id)
    }

    /// Whether it is under another one, and whether it is over another one.
    pub fn can_reorder(&self) -> [bool; 2] {
        let place = self.place_of_selected();
        [
            place.is_some_and(|place| place + 1 < self.objects().len()),
            place.is_some_and(|place| place > 0),
        ]
    }

    /// Takes the selected object over all the others, or under them.
    pub fn reorder(&mut self, to_front: bool) {
        let Some(place) = self.place_of_selected() else {
            return;
        };
        self.settle();
        self.change(None, |step| {
            let object = step.doc.objects.remove(place);
            let place = if to_front { step.doc.objects.len() } else { 0 };
            step.doc.objects.insert(place, object);
        });
    }

    /// What the options of the tool show: how the selected object looks or, without one, how the next one will.
    pub fn style(&self) -> Option<Kind> {
        let next = match self.tool {
            Tool::Draw => Kind::Stroke(self.styles.stroke.clone()),
            Tool::Text => Kind::Text(self.styles.text.clone()),
            Tool::Shapes => Kind::Shape(self.styles.shape),
            Tool::Pixelate => Kind::Pixelate(self.styles.pixelate),
            Tool::Crop | Tool::Rotate | Tool::Adjust => return None,
        };
        let selected = self.selected();
        Some(selected.map_or(next, |object| object.kind.clone()))
    }

    /// Changes how the selected object looks, and the next ones like it.
    pub fn restyle(&mut self, look: &Look, part: Option<Part>) {
        let mut next = match self.tool {
            Tool::Draw => Kind::Stroke(self.styles.stroke.clone()),
            Tool::Text => Kind::Text(self.styles.text.clone()),
            Tool::Shapes => Kind::Shape(self.styles.shape),
            Tool::Pixelate => Kind::Pixelate(self.styles.pixelate),
            Tool::Crop | Tool::Rotate | Tool::Adjust => return,
        };
        restyle(&mut next, look);
        match next {
            Kind::Stroke(stroke) => self.styles.stroke = stroke,
            Kind::Text(text) => self.styles.text = text,
            Kind::Shape(shape) => self.styles.shape = shape,
            Kind::Pixelate(pixelate) => self.styles.pixelate = pixelate,
        }
        if let Some(mut object) = self.selected().cloned() {
            restyle(&mut object.kind, look);
            self.put(object, part);
        }
    }

    /// The next shapes are of this kind. The selected one stays as it is, and it is not selected any more.
    pub fn choose_figure(&mut self, figure: Figure) {
        self.select(None);
        self.styles.shape.figure = figure;
    }

    /// The part of the picture that the frame leaves.
    pub fn frame(&self) -> Crop {
        let step = self.history.now();
        step.frame
            .unwrap_or_else(|| step.doc.geometry.kept(self.picture))
    }

    /// Where the frame is in what is on screen, at 100 %: left, top, width and height.
    pub fn frame_on_screen(&self) -> [f64; 4] {
        let mut geometry = self.history.now().doc.geometry;
        geometry.set_crop(Some(self.frame()));
        geometry.frame(self.picture)
    }

    pub fn has_moved_frame(&self) -> bool {
        self.history.now().frame.is_some()
    }

    pub fn proportion(&self) -> Proportion {
        self.history.now().proportion
    }

    fn ratio(&self) -> Option<f64> {
        let step = self.history.now();
        let turned = step.doc.geometry.turned(self.picture);
        step.proportion.ratio(turned)
    }

    /// Pulls from the frame, which was `from` before. `by` is in pixels of the result.
    pub fn pull(&mut self, from: Crop, handle: Handle, by: [f64; 2]) {
        let (picture, ratio) = (self.picture, self.ratio());
        let geometry = self.history.now().doc.geometry;
        let frame = geometry.pulled(picture, from, handle, by, ratio);
        self.set_frame(frame, Some(Part::Frame), |step| step.by_hand = Some(frame));
    }

    fn set_frame(&mut self, frame: Crop, part: Option<Part>, act: impl FnOnce(&mut Step)) {
        self.is_framing = true;
        let is_same = self.history.now().doc.geometry.kept(self.picture) == frame;
        self.change(part, |step| {
            step.frame = (!is_same).then_some(frame);
            act(step);
        });
    }

    pub fn keep(&mut self, proportion: Proportion) {
        let step = self.history.now();
        let geometry = step.doc.geometry;
        let from = step.by_hand.unwrap_or_else(|| geometry.kept(self.picture));
        let ratio = proportion.ratio(geometry.turned(self.picture));
        let frame = match ratio {
            Some(ratio) => geometry.with_ratio(self.picture, from, ratio),
            None => self.frame(),
        };
        self.set_frame(frame, None, |step| step.proportion = proportion);
    }

    /// Leaves only what is in the frame.
    pub fn apply(&mut self) {
        if !self.has_moved_frame() {
            return;
        }
        let doc = self.edited();
        self.change(None, |step| {
            step.doc = doc;
            step.frame = None;
            step.by_hand = None;
        });
        self.is_framing = false;
    }

    /// Whether there is a frame or a crop to take away.
    pub fn is_cropped(&self) -> bool {
        self.edited().geometry.has_crop()
    }

    /// The whole picture again.
    pub fn reset_crop(&mut self) {
        self.is_framing = true;
        self.change(None, |step| {
            let mut doc = step.doc.clone();
            doc.geometry.set_crop(None);
            *step = Step {
                doc,
                ..Step::default()
            };
        });
    }

    /// Changes the turns and the flips.
    pub fn turn(&mut self, act: impl FnOnce(&mut Geometry)) {
        self.change(None, |step| {
            act(&mut step.doc.geometry);
            // On its side, 16:9 is another one.
            if !matches!(step.proportion, Proportion::Square | Proportion::Original) {
                step.proportion = Proportion::Free;
            }
        });
    }

    pub fn tilt(&self) -> i16 {
        self.history.now().doc.geometry.tilt()
    }

    pub fn set_tilt(&mut self, tilt: i16) {
        self.change(Some(Part::Tilt), |step| step.doc.geometry.set_tilt(tilt));
    }

    pub fn adjust(&self) -> Adjust {
        self.history.now().doc.adjust
    }

    /// Changes one of the three values.
    pub fn set_adjust(&mut self, part: Part, value: i8) {
        self.change(Some(part), |step| {
            let adjust = &mut step.doc.adjust;
            match part {
                Part::Brightness => adjust.brightness = value,
                Part::Contrast => adjust.contrast = value,
                Part::Saturation => adjust.saturation = value,
                _ => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Size = [4000, 3000];
    const LAST: Handle = Handle::LAST;

    fn pull(session: &mut Session, by: [f64; 2]) {
        session.pull(session.frame(), LAST, by);
        session.settle();
    }

    #[test]
    fn nothing_is_edited_until_something_changes() {
        let mut session = Session::new(PICTURE);
        assert!(!session.is_edited() && !session.can_undo() && !session.is_cropped());
        assert_eq!(session.size(), PICTURE);
        pull(&mut session, [-1000.0, -500.0]);
        // It counts although it is not applied, because it is on screen.
        assert!(session.is_edited() && session.is_cropped() && session.has_moved_frame());
        assert_eq!(session.size(), [3000, 2500]);
        pull(&mut session, [1000.0, 500.0]);
        assert!(!session.is_edited() && !session.has_moved_frame());
    }

    #[test]
    fn after_a_crop_the_whole_picture_is_still_there() {
        let mut session = Session::new(PICTURE);
        assert_eq!(session.shown().1, Shown::Whole);
        pull(&mut session, [-1000.0, -500.0]);
        assert_eq!(session.shown_size(), PICTURE);
        session.apply();
        assert_eq!(session.shown().1, Shown::Result);
        assert_eq!(session.shown_size(), [3000, 2500]);
        // P12/AC-3.
        session.choose(Tool::Rotate);
        session.choose(Tool::Crop);
        assert_eq!(session.shown_size(), PICTURE);
        assert_eq!(session.frame_on_screen(), [0.0, 0.0, 3000.0, 2500.0]);
        session.reset_crop();
        assert_eq!(session.frame_on_screen(), [0.0, 0.0, 4000.0, 3000.0]);
        session.undo();
        assert_eq!(session.size(), [3000, 2500]);
    }

    #[test]
    fn a_frame_is_applied_when_another_tool_is_chosen() {
        let mut session = Session::new(PICTURE);
        pull(&mut session, [-1000.0, -500.0]);
        session.choose(Tool::Adjust);
        assert!(!session.has_moved_frame());
        assert_eq!(session.shown_size(), [3000, 2500]);
        session.undo();
        // The frame is there again, with its tool.
        assert!(session.is_framing() && session.has_moved_frame());
        assert_eq!(session.size(), [3000, 2500]);
    }

    #[test]
    fn everything_can_be_undone_and_done_again() {
        let mut session = Session::new(PICTURE);
        let acts: [fn(&mut Session); 9] = [
            |session| session.keep(Proportion::SixteenNine),
            |session| pull(session, [-900.0, 0.0]),
            |session| session.apply(),
            |session| session.turn(|geometry| geometry.turn(1)),
            |session| session.turn(Geometry::flip_across),
            |session| (1..30).for_each(|tilt| session.set_tilt(tilt)),
            |session| (1..9).for_each(|value| session.set_adjust(Part::Contrast, value)),
            |session| session.set_adjust(Part::Saturation, -40),
            |session| session.reset_crop(),
        ];
        let mut seen = vec![(session.edited(), session.size())];
        for act in acts {
            act(&mut session);
            session.settle();
            seen.push((session.edited(), session.size()));
        }
        let mut back = seen.clone();
        while let Some(expected) = back.pop() {
            assert_eq!((session.edited(), session.size()), expected);
            assert_eq!(session.can_undo(), !back.is_empty());
            session.undo();
        }
        assert!(!session.is_edited());
        for expected in &seen {
            assert_eq!((session.edited(), session.size()), *expected);
            session.redo();
        }
        assert!(!session.can_redo());
    }

    #[test]
    fn a_reset_of_the_crop_leaves_the_rest() {
        let mut session = Session::new(PICTURE);
        session.choose(Tool::Adjust);
        session.set_adjust(Part::Brightness, 20);
        session.choose(Tool::Rotate);
        session.turn(|geometry| geometry.turn(1));
        session.choose(Tool::Crop);
        pull(&mut session, [-100.0, -100.0]);
        session.reset_crop();
        assert_eq!(session.adjust().brightness, 20);
        assert_eq!(session.size(), [3000, 4000]);
        assert!(!session.is_cropped());
    }

    #[test]
    fn trying_proportions_does_not_make_the_frame_smaller() {
        let mut session = Session::new(PICTURE);
        for proportion in Proportion::ALL {
            session.keep(proportion);
        }
        session.keep(Proportion::FourThree);
        assert_eq!(session.size(), PICTURE);
        assert!(!session.is_edited());
        session.keep(Proportion::Square);
        assert_eq!(session.size(), [3000, 3000]);
        pull(&mut session, [-500.0, -100.0]);
        assert_eq!(session.size(), [2900, 2900]);
        // From the last one that was moved by hand.
        session.keep(Proportion::SixteenNine);
        session.keep(Proportion::Square);
        assert_eq!(session.size(), [2900, 2900]);
        // A turn leaves a square as a square, and nothing else.
        session.choose(Tool::Rotate);
        session.turn(|geometry| geometry.turn(1));
        assert_eq!(session.proportion(), Proportion::Square);
        session.choose(Tool::Crop);
        session.keep(Proportion::ThreeTwo);
        session.choose(Tool::Rotate);
        session.turn(|geometry| geometry.turn(1));
        assert_eq!(session.proportion(), Proportion::Free);
    }

    fn shape_of(session: &Session, id: u32) -> Shape {
        match session.object(id).map(|object| &object.kind) {
            Some(Kind::Shape(shape)) => *shape,
            other => panic!("{other:?}"),
        }
    }

    /// One of each, drawn as the user does it: a stroke, an arrow, a rectangle and a text.
    fn with_objects() -> (Session, [u32; 4]) {
        let mut session = Session::new(PICTURE);
        session.choose(Tool::Draw);
        let stroke = session.begin_stroke([100.0, 100.0]);
        for x in 1..30 {
            session.draw_to(stroke, [100.0 + f64::from(x) * 10.0, 120.0], 1.0, false);
        }
        session.choose(Tool::Shapes);
        session.choose_figure(Figure::Arrow);
        let arrow = session.begin_shape([500.0, 500.0]);
        session.draw_to(arrow, [900.0, 700.0], 1.0, false);
        session.choose_figure(Figure::Rectangle);
        let rectangle = session.begin_shape([1000.0, 1000.0]);
        session.draw_to(rectangle, [1400.0, 1300.0], 1.0, false);
        session.choose(Tool::Text);
        let mut text = session.new_text([2000.0, 2000.0]);
        let id = text.id;
        if let Kind::Text(text) = &mut text.kind {
            text.content = "Ñandú".to_owned();
            text.extent = [f64::from(text.size) * 2.5, f64::from(text.size)];
        }
        session.put(text, None);
        (session, [stroke, arrow, rectangle, id])
    }

    /// FR-11/AC-4 and P13/AC-5: each change is one step, and going back undoes only that one.
    #[test]
    fn each_change_of_an_object_is_undone_alone() {
        let (mut session, [stroke, arrow, rectangle, text]) = with_objects();
        let mut seen = vec![session.edited()];
        let step = |session: &mut Session, act: &dyn Fn(&mut Session)| {
            act(session);
            session.settle();
            session.edited()
        };
        type Act<'a> = &'a dyn Fn(&mut Session, &Object);
        let acts: [(u32, Act); 9] = [
            (stroke, &|session, object| {
                (1..9).for_each(|by| session.move_object(object, [f64::from(by), 4.0]));
            }),
            (rectangle, &|session, object| {
                (1..9).for_each(|by| {
                    session.pull_object(object, LAST, [f64::from(by), 40.0], false);
                });
            }),
            (text, &|session, object| {
                (1..9).for_each(|by| {
                    session.pull_object(object, LAST, [f64::from(by) * 50.0, 0.0], false);
                });
            }),
            (arrow, &|session, object| {
                (1..9).for_each(|by| {
                    session.move_end(object, 1, [900.0, 700.0 + f64::from(by)], false);
                });
            }),
            (text, &|session, object| {
                (1..9).for_each(|by| session.turn_object(object, f64::from(by) / 10.0, false));
            }),
            (arrow, &|session, _| {
                session.restyle(&Look::Colour(0x1E6FD9), None);
            }),
            (stroke, &|session, _| {
                (20..30).for_each(|width| {
                    session.restyle(&Look::Thickness(width), Some(Part::Thickness));
                });
            }),
            (stroke, &|session, _| session.reorder(true)),
            (rectangle, &|session, _| session.delete_selected()),
        ];
        for (id, act) in acts {
            let after = step(&mut session, &|session| {
                session.select(Some(id));
                let object = session.selected().unwrap().clone();
                act(session, &object);
            });
            assert_ne!(Some(&after), seen.last());
            seen.push(after);
        }
        assert_eq!(session.objects().len(), 3);
        let mut back = seen.clone();
        while let Some(expected) = back.pop() {
            assert_eq!(session.edited(), expected);
            session.undo();
        }
        // The four that were put at the beginning, one by one.
        for left in [2, 1, 0] {
            assert_eq!(session.objects().len(), left + 1);
            session.undo();
        }
        assert!(session.objects().is_empty() && !session.is_edited() && !session.can_undo());
        while session.can_redo() {
            session.redo();
        }
        assert_eq!(Some(&session.edited()), seen.last());
    }

    /// A drag that goes on after its object is gone neither brings it back nor takes away what can be done again.
    #[test]
    fn what_is_gone_is_not_brought_back_by_a_drag() {
        let (mut session, [_, arrow, rectangle, text]) = with_objects();
        for id in [arrow, rectangle, text] {
            session.select(Some(id));
            let start = session.selected().unwrap().clone();
            let count = session.objects().len();
            session.move_object(&start, [5.0, 5.0]);
            for is_undone in [false, true] {
                if is_undone {
                    session.undo();
                    while session.object(id).is_some() {
                        session.undo();
                    }
                } else {
                    session.delete_selected();
                }
                let before = (session.edited(), session.can_redo());
                session.move_object(&start, [9.0, 9.0]);
                session.pull_object(&start, LAST, [9.0, 9.0], false);
                session.turn_object(&start, 1.0, false);
                session.move_end(&start, 1, [9.0, 9.0], false);
                assert_eq!((session.edited(), session.can_redo()), before);
            }
            while session.can_redo() {
                session.redo();
            }
            session.undo();
            assert_eq!(session.objects().len(), count);
        }
    }

    #[test]
    fn what_a_text_takes_is_not_a_change() {
        let (mut session, [.., id]) = with_objects();
        let Kind::Text(text) = session.object(id).unwrap().kind.clone() else {
            unreachable!()
        };
        session.select(Some(id));
        session.restyle(&Look::Bold(true), None);
        session.measured(id, &text, [77.0, 33.0]);
        // It was the one before.
        let area = |session: &Session| session.object(id).unwrap().kind.area();
        assert_ne!(area(&session)[2], 77.0);
        session.undo();
        assert_eq!(area(&session), [0.0, 0.0, 77.0, 33.0]);
        assert!(session.can_redo());
    }

    #[test]
    fn an_object_is_selected_where_it_is_seen_with_its_tool() {
        let (mut session, [stroke, arrow, rectangle, text]) = with_objects();
        for turns in 0..4 {
            session.choose(Tool::Rotate);
            session.turn(|geometry| geometry.turn(1));
            if turns == 2 {
                session.turn(Geometry::flip_across);
                session.set_tilt(77);
                session.settle();
            }
            session.choose(Tool::Draw);
            for (id, tool, at) in [
                (stroke, Tool::Draw, [250.0, 120.0]),
                (arrow, Tool::Shapes, [700.0, 600.0]),
                (rectangle, Tool::Shapes, [1200.0, 1002.0]),
                (text, Tool::Text, [2030.0, 2000.0]),
            ] {
                // The place in the original, wherever it is seen now.
                let at = session.view().apply(at);
                assert_eq!(session.object_at(at, 3.0), Some(id), "{turns}");
                session.select(Some(id));
                assert_eq!((session.tool(), session.selected().unwrap().id), (tool, id));
            }
            // An outline has nothing inside.
            let inside = session.view().apply([1200.0, 1150.0]);
            assert_eq!(session.object_at(inside, 3.0), None);
        }
        session.choose(Tool::Crop);
        assert!(session.selected().is_none());
    }

    /// P13/AC-3: what is new is upright for the user, and P13/AC-2: from then on it goes with the picture.
    #[test]
    fn what_is_new_is_upright_after_a_turn() {
        for act in [
            |geometry: &mut Geometry| geometry.turn(1),
            |geometry: &mut Geometry| geometry.flip_across(),
            |geometry: &mut Geometry| geometry.set_tilt(-123),
        ] {
            let mut session = Session::new(PICTURE);
            session.turn(act);
            session.choose(Tool::Text);
            let mut text = session.new_text([1000.0, 900.0]);
            let seen = text.placement.then(&session.view());
            let near = |one: f64, other: f64| (one - other).abs() < 1e-9;
            assert!(near(seen.turn[0][0], 1.0) && near(seen.turn[1][1], 1.0));
            assert!(near(seen.turn[0][1], 0.0) && near(seen.turn[1][0], 0.0));
            if let Kind::Text(text) = &mut text.kind {
                text.content = "a".to_owned();
            }
            let id = text.id;
            session.put(text, None);
            session.choose(Tool::Rotate);
            session.turn(|geometry| geometry.turn(1));
            let seen = session.object(id).unwrap().placement.then(&session.view());
            assert!(near(seen.turn[0][0], 0.0) && near(seen.turn[1][0], 1.0));
        }
    }

    /// FR-15/AC-4, also when the image is turned.
    #[test]
    fn with_shift_a_shape_is_regular_for_the_user() {
        let mut session = Session::new(PICTURE);
        session.turn(|geometry| geometry.set_tilt(100));
        session.choose(Tool::Shapes);
        let square = session.begin_shape([500.0, 500.0]);
        session.draw_to(square, [700.0, 560.0], 1.0, true);
        let [from, to] = shape_of(&session, square).ends;
        let sides = [to[0] - from[0], to[1] - from[1]];
        assert!((sides[0] - 200.0).abs() < 1e-6 && (sides[1] - 200.0).abs() < 1e-6);
        session.choose_figure(Figure::Line);
        let line = session.begin_shape([500.0, 500.0]);
        session.draw_to(line, [700.0, 520.0], 1.0, true);
        let view = session.view();
        let ends = |session: &Session| {
            let ends = session.object(line).unwrap().ends().unwrap();
            ends.map(|end| view.apply(end))
        };
        let [from, to] = ends(&session);
        assert!((from[1] - to[1]).abs() < 1e-6 && (to[0] - 700.0).abs() < 1e-6);
        // Also afterwards, from the other end.
        let start = session.object(line).unwrap().clone();
        session.move_end(&start, 0, [690.0, 200.0], true);
        let [from, to] = ends(&session);
        assert!((from[0] - to[0]).abs() < 1e-6 && (from[1] - 200.0).abs() < 1e-6);
    }

    #[test]
    fn a_turn_with_shift_ends_in_a_known_angle() {
        let (mut session, [_, _, rectangle, _]) = with_objects();
        session.turn(Geometry::flip_across);
        session.select(Some(rectangle));
        let start = session.selected().unwrap().clone();
        let angle = |session: &Session| {
            let seen = session.selected().unwrap().placement.then(&session.view());
            // From the way in which it is seen without any turn, in a mirror.
            (-seen.turn[1][0]).atan2(-seen.turn[0][0]).to_degrees()
        };
        session.turn_object(&start, 0.5, false);
        assert!((angle(&session) - 0.5_f64.to_degrees()).abs() < 1e-6);
        session.turn_object(&start, 0.5, true);
        assert!((angle(&session) - 30.0).abs() < 1e-6, "{}", angle(&session));
    }

    /// FR-13/AC-2 and FR-15/AC-3.
    #[test]
    fn the_options_are_those_of_what_is_selected_and_of_the_next_ones() {
        let (mut session, [stroke, arrow, ..]) = with_objects();
        session.choose(Tool::Draw);
        session.restyle(&Look::Colour(0x2A9D4A), None);
        session.restyle(&Look::Opacity(0), None);
        session.restyle(&Look::Thickness(900), None);
        assert_eq!(
            session.object(stroke).unwrap().kind.colour(),
            Some(0xFFD60A)
        );
        let next = session.begin_stroke([0.0, 0.0]);
        let Kind::Stroke(next) = &session.object(next).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(
            (next.colour, next.opacity, next.thickness),
            (0x2A9D4A, LEAST_OPACITY, MOST_THICKNESS)
        );
        session.select(Some(arrow));
        assert_eq!(session.style().unwrap().colour(), Some(0xE5383B));
        session.restyle(&Look::Opacity(40), None);
        assert_eq!(shape_of(&session, arrow).opacity, 40);
        // Another kind of shape is for the next one.
        session.choose_figure(Figure::Ellipse);
        assert_eq!(shape_of(&session, arrow).figure, Figure::Arrow);
        let ellipse = session.begin_shape([0.0; 2]);
        let ellipse = shape_of(&session, ellipse);
        assert_eq!((ellipse.figure, ellipse.opacity), (Figure::Ellipse, 40));
    }

    #[test]
    fn a_text_without_letters_is_not_there() {
        let (mut session, [.., id]) = with_objects();
        session.select(Some(id));
        let mut text = session.selected().unwrap().clone();
        if let Kind::Text(text) = &mut text.kind {
            text.content.clear();
        }
        session.put(text, None);
        assert!(session.object(id).is_none() && session.selected().is_none());
        session.undo();
        assert!(session.object(id).is_some());
        let mut session = Session::new(PICTURE);
        let empty = session.new_text([0.0; 2]);
        session.put(empty, None);
        assert!(!session.can_undo());
    }
}
