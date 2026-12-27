//! What the user is doing to an image: each change is a step that can be undone (FR-11). It draws nothing.

use leview_core::edit::{Adjust, Crop, EditDoc, Geometry, Handle, History, Proportion};
use leview_core::picture::Size;
use leview_image::compose::Shown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Crop,
    Rotate,
    Adjust,
}

/// What a drag or a held key goes on changing, which is a single step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Frame,
    Tilt,
    Brightness,
    Contrast,
    Saturation,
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

pub struct Session {
    picture: Size,
    history: History<Step, Part>,
    tool: Tool,
    /// The crop tool shows the whole picture and the frame. After applying it, it shows the result.
    is_framing: bool,
}

impl Session {
    pub fn new(picture: Size) -> Self {
        Self {
            picture,
            history: History::new(Step::default()),
            tool: Tool::Crop,
            is_framing: true,
        }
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
    }

    /// What was being dragged has been let go of.
    pub fn settle(&mut self) {
        self.history.settle();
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
                Part::Frame | Part::Tilt => {}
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
}
