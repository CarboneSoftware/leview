//! The pixels of the image that is being edited, and how a part of them is drawn with the edits. It works on background
//! threads: only [`Canvas::has`] is for the UI thread. Freeing it takes long too, if the image is large.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use leview_core::Error;
use leview_core::edit::Adjust;
use leview_image::compose::{Mixed, Part, Source};
use leview_win::drawing::Painter;

use crate::workers::{Picture, Pixels};

pub struct Canvas {
    /// What an export worker is lent to save it. It is the same memory as that of `source`: while an image is edited there is
    /// only one copy of it here.
    picture: Arc<Picture>,
    source: Source<'static>,
    /// Drawing is done by one thread at a time.
    painter: Mutex<Option<Painter>>,
    /// The last part that was drawn to be kept, without its colours, so that other ones do not need another drawing. It is
    /// never larger than the stage.
    kept: Mutex<Option<(Part, Arc<Mixed>)>>,
    /// The next drawings fail, for the tests.
    #[cfg(test)]
    pub fails: AtomicBool,
}

impl Canvas {
    pub fn new(picture: Picture) -> Result<Self, Error> {
        let (picture, pixels) = picture.keep()?;
        let source = Source::new(pixels, picture.size, picture.has_alpha)?.with_smaller()?;
        Ok(Self {
            picture: Arc::new(picture),
            source,
            painter: Mutex::default(),
            kept: Mutex::default(),
            #[cfg(test)]
            fails: AtomicBool::default(),
        })
    }

    pub fn picture(&self) -> &Arc<Picture> {
        &self.picture
    }

    /// Whether a part is kept, so that only its colours are left to do.
    pub fn has(&self, part: &Part) -> bool {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref().is_some_and(|(of, _)| of == part)
    }

    fn kept(&self, part: &Part) -> Option<Arc<Mixed>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = kept.as_ref().filter(|(of, _)| of == part);
        kept.map(|(_, mixed)| mixed.clone())
    }

    /// Draws a part with those colours. Nothing if `stop` is set before it ends. With `keeps`, the part is kept in the place
    /// of the one before.
    pub fn draw(
        &self,
        part: &Part,
        adjust: Adjust,
        keeps: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Pixels>, Error> {
        #[cfg(test)]
        if self.fails.load(Ordering::Relaxed) {
            return Err(Error::new(leview_core::ErrorKind::TooLarge, "a test"));
        }
        let pixels = |bytes| {
            let size = part.drawing.out;
            Ok(Some(Pixels { size, bytes }))
        };
        if let Some(mixed) = self.kept(part) {
            return pixels(mixed.with(adjust)?);
        }
        let is_needed = || !stop.load(Ordering::Relaxed);
        let mixed = {
            let mut painter = self.painter.lock().unwrap_or_else(PoisonError::into_inner);
            let painter = match &mut *painter {
                Some(painter) => painter,
                none => none.insert(Painter::new()?),
            };
            Mixed::draw(&self.source, part, painter, &is_needed)?
        };
        let Some(mixed) = mixed else {
            return Ok(None);
        };
        if !keeps {
            return pixels(mixed.into_with(adjust));
        }
        let mixed = Arc::new(mixed);
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let old = kept.replace((*part, mixed.clone()));
        drop(kept);
        // Out of the lock, for which the UI thread may be waiting.
        drop(old);
        pixels(mixed.with(adjust)?)
    }
}
