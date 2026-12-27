//! Undo and redo: each step is a whole value, so going back never has to work anything out.

/// A value and those that it had before, one for each thing that the user did.
#[derive(Clone, Debug)]
pub struct History<T, G> {
    before: Vec<T>,
    now: T,
    after: Vec<T>,
    /// What is still changing in the last step, such as a slider that is being dragged.
    going: Option<G>,
}

impl<T: Clone + PartialEq, G: PartialEq> History<T, G> {
    pub fn new(start: T) -> Self {
        Self {
            before: Vec::new(),
            now: start,
            after: Vec::new(),
            going: None,
        }
    }

    pub fn now(&self) -> &T {
        &self.now
    }

    /// Whether something is not as at the beginning.
    pub fn has_changed(&self) -> bool {
        self.before.first().is_some_and(|start| *start != self.now)
    }

    /// One more step. It is the same one as the last while `part` is, until [`Self::settle`]. It says whether something
    /// has changed.
    pub fn change(&mut self, value: T, part: Option<G>) -> bool {
        let is_same_step = part.is_some() && part == self.going;
        if self.now == value {
            return false;
        }
        self.after.clear();
        let old = std::mem::replace(&mut self.now, value);
        if !is_same_step {
            self.before.push(old);
        } else if self.before.last() == Some(&self.now) {
            // It has gone back to where it was, so nothing was done.
            self.before.pop();
            self.going = None;
            return true;
        }
        self.going = part;
        true
    }

    /// What was changing has stopped: the next change is another step.
    pub fn settle(&mut self) {
        self.going = None;
    }

    /// The same, if this is what was changing.
    pub fn settle_part(&mut self, part: &G) {
        if self.going.as_ref() == Some(part) {
            self.settle();
        }
    }

    /// Writes down in every step something that follows from it and that was not known yet. It is not a change.
    pub fn amend(&mut self, mut act: impl FnMut(&mut T)) {
        let now = std::iter::once(&mut self.now);
        for value in self.before.iter_mut().chain(now).chain(&mut self.after) {
            act(value);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.after.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.settle();
        let Some(before) = self.before.pop() else {
            return false;
        };
        self.after.push(std::mem::replace(&mut self.now, before));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.settle();
        let Some(after) = self.after.pop() else {
            return false;
        };
        self.before.push(std::mem::replace(&mut self.now, after));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Numbers = History<u32, char>;

    #[test]
    fn every_step_goes_back_and_forward() {
        let mut history = Numbers::new(0);
        assert!(!history.can_undo() && !history.can_redo() && !history.has_changed());
        for step in 1..=20 {
            assert!(history.change(step, None));
        }
        for step in (0..20).rev() {
            assert!(history.undo());
            assert_eq!(*history.now(), step);
        }
        assert!(!history.undo() && !history.has_changed());
        for step in 1..=20 {
            assert!(history.redo());
            assert_eq!(*history.now(), step);
        }
        assert!(!history.redo() && history.has_changed());
    }

    #[test]
    fn what_is_undone_is_lost_when_something_else_is_done() {
        let mut history = Numbers::new(0);
        history.change(1, None);
        history.change(2, None);
        history.undo();
        history.change(5, None);
        assert!(!history.can_redo());
        history.undo();
        assert_eq!(*history.now(), 1);
    }

    #[test]
    fn a_drag_is_one_step() {
        let mut history = Numbers::new(0);
        for value in 1..10 {
            history.change(value, Some('a'));
        }
        history.settle();
        history.change(20, Some('a'));
        history.change(21, Some('a'));
        // Another control, without the first one having ended.
        history.change(30, Some('b'));
        for expected in [21, 9, 0] {
            assert!(history.undo());
            assert_eq!(*history.now(), expected);
        }
        assert!(!history.can_undo());
        // After an undo, the same control makes another step.
        history.redo();
        history.change(8, Some('a'));
        history.undo();
        assert_eq!(*history.now(), 9);
    }

    #[test]
    fn only_what_was_changing_is_settled() {
        let mut history = Numbers::new(0);
        history.change(1, Some('a'));
        history.settle_part(&'b');
        history.change(2, Some('a'));
        history.settle_part(&'a');
        history.change(3, Some('a'));
        history.undo();
        assert_eq!(*history.now(), 2);
        // It reaches every step, and there are as many as before.
        history.amend(|value| *value += 10);
        assert!(history.redo());
        assert_eq!(*history.now(), 13);
        assert!(history.undo() && history.undo() && !history.undo());
        assert_eq!(*history.now(), 10);
    }

    #[test]
    fn a_drag_that_ends_where_it_began_is_nothing() {
        let mut history = Numbers::new(0);
        history.change(7, None);
        history.change(8, Some('a'));
        assert!(history.change(7, Some('a')));
        assert!(!history.change(7, None));
        history.undo();
        assert_eq!(*history.now(), 0);
        assert!(!history.can_undo());
    }
}
