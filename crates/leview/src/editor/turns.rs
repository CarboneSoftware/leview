//! What the user does is done in the order in which the user does it.
//!
//! Some things have to know where the letters of the text that is being written are, and that is worked out on another thread.
//! Until it is known they wait, and then everything that comes after them waits as well: more letters, the clipboard, an undo,
//! another tool, saving or leaving. So nothing ever looks at an edit that is half done. Almost always nothing waits, and then
//! each thing is done at once.

use std::collections::VecDeque;

use gpui::{App, Context, Window};

use super::ImageEditor;

type Act = Box<dyn FnOnce(&mut ImageEditor, &mut Window, &mut Context<ImageEditor>)>;

struct Deed {
    /// It has to be known where the letters are.
    needs_places: bool,
    act: Act,
}

#[derive(Default)]
pub(super) struct Turns {
    waiting: VecDeque<Deed>,
    /// While one of them is done, those that are part of it and have to wait. They go before the rest.
    parts: Option<VecDeque<Deed>>,
}

impl ImageEditor {
    /// Whether something that the user has done is still to be done.
    pub fn is_busy(&self) -> bool {
        !self.turns.waiting.is_empty()
    }

    /// Does something after all that the user did before. With `needs_places`, also not until it is known where the letters
    /// are, or that nobody will know.
    pub(super) fn in_turn(
        &mut self,
        needs_places: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let before = self.turns.parts.as_ref().unwrap_or(&self.turns.waiting);
        if before.is_empty() && (!needs_places || self.is_laid_out()) {
            return act(self, window, cx);
        }
        let deed = Deed {
            needs_places,
            act: Box::new(act),
        };
        let turns = &mut self.turns;
        turns
            .parts
            .as_mut()
            .unwrap_or(&mut turns.waiting)
            .push_back(deed);
    }

    /// Does what is waiting, until something has to wait more.
    pub(super) fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        loop {
            let is_known = self.is_laid_out();
            let next = self
                .turns
                .waiting
                .pop_front_if(|deed| is_known || !deed.needs_places);
            let Some(deed) = next else {
                return;
            };
            self.turns.parts = Some(VecDeque::new());
            (deed.act)(self, window, cx);
            let parts = self.turns.parts.take().unwrap_or_default();
            for part in parts.into_iter().rev() {
                self.turns.waiting.push_front(part);
            }
        }
    }

    /// Tells somebody else when all that the user did before is done. It is never while this is being changed.
    pub fn when_done(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        tell: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        self.in_turn(false, window, cx, move |_, window, cx| {
            window.defer(cx, tell)
        });
    }
}
