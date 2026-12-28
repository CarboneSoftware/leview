//! The pixels of the image that is being edited, and how a part of them is drawn with the edits. It works on background
//! threads: only [`Canvas::has`] is for the UI thread. Freeing it takes long too, if the image is large.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use leview_core::Error;
use leview_core::edit::{Adjust, EditDoc, Object, Text};
use leview_image::compose::{Look, Mixed, Mosaics, Over, Part, Source};
use leview_win::drawing::Painter;
use leview_win::fonts::{Family, Fonts};
use leview_win::letters::Letters;

use crate::workers::{Picture, Pixels};

struct Below {
    part: Part,
    adjust: Adjust,
    /// How many of the lowest objects it has.
    objects: usize,
    /// All those of the last drawing.
    last: Vec<Object>,
    mixed: Mixed,
}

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
    /// The same part with its colours and the objects that were not changing the last time. While one is drawn or moved, only
    /// that one and those over it are drawn again.
    below: Mutex<Option<Below>>,
    mosaics: Mutex<Mosaics>,
    fonts: Arc<Fonts>,
    families: Vec<Family>,
    /// The letters of the texts that were drawn last, by their objects.
    letters: Mutex<HashMap<u32, (Text, Arc<Letters>)>>,
    /// The next drawings fail, for the tests.
    #[cfg(test)]
    pub fails: AtomicBool,
}

impl Canvas {
    pub fn new(picture: Picture) -> Result<Self, Error> {
        let (picture, pixels) = picture.keep()?;
        let source = Source::new(pixels, picture.size, picture.has_alpha)?.with_smaller()?;
        let fonts = Fonts::new()?;
        Ok(Self {
            picture: Arc::new(picture),
            source,
            painter: Mutex::default(),
            kept: Mutex::default(),
            below: Mutex::default(),
            mosaics: Mutex::default(),
            families: fonts.families(),
            fonts: Arc::new(fonts),
            letters: Mutex::default(),
            #[cfg(test)]
            fails: AtomicBool::default(),
        })
    }

    pub fn picture(&self) -> &Arc<Picture> {
        &self.picture
    }

    pub fn fonts(&self) -> &Arc<Fonts> {
        &self.fonts
    }

    /// The fonts that the user can choose.
    pub fn families(&self) -> &[Family] {
        &self.families
    }

    /// What goes over the picture. The letters come from the same code as those of the file.
    fn over(&self, objects: &[Object]) -> Result<Over, Error> {
        let mut letters = self.letters.lock().unwrap_or_else(PoisonError::into_inner);
        letters.retain(|id, _| objects.iter().any(|object| object.id == *id));
        Over::new(objects, |object, text| {
            if let Some((of, letters)) = letters.get(&object.id)
                && of == text
            {
                return Ok(letters.clone());
            }
            let new = Arc::new(self.fonts.letters(text)?);
            letters.insert(object.id, (text.clone(), new.clone()));
            Ok(new)
        })
    }

    /// Whether a part is kept, so that only its colours and what is over it are left to do.
    pub fn has(&self, part: &Part) -> bool {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref().is_some_and(|(of, _)| of == part)
    }

    fn kept(&self, part: &Part) -> Option<Arc<Mixed>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = kept.as_ref().filter(|(of, _)| of == part);
        kept.map(|(_, mixed)| mixed.clone())
    }

    /// Draws a part of an edited image. Nothing if `stop` is set before it ends. With `keeps`, the part is kept in the place of the one before.
    pub fn draw(
        &self,
        part: &Part,
        doc: &EditDoc,
        keeps: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Pixels>, Error> {
        #[cfg(test)]
        if self.fails.load(Ordering::Relaxed) {
            return Err(Error::new(leview_core::ErrorKind::TooLarge, "a test"));
        }
        let is_needed = || !stop.load(Ordering::Relaxed);
        let mut painter = self.painter.lock().unwrap_or_else(PoisonError::into_inner);
        let painter = match &mut *painter {
            Some(painter) => painter,
            none => none.insert(Painter::new()?),
        };
        let over = self.over(&doc.objects)?;
        let look = Look {
            geometry: part.geometry,
            shown: part.shown,
            adjust: doc.adjust,
        };
        let mut mosaics = self.mosaics.lock().unwrap_or_else(PoisonError::into_inner);
        if !mosaics.follow(&self.source, &look, &over, painter, &is_needed)? {
            return Ok(None);
        }
        let all = doc.objects.len();
        let pixels = |mixed: Option<Mixed>| {
            let size = part.drawing.out;
            Ok(mixed.map(|mixed| Pixels {
                size,
                bytes: mixed.into_bytes(),
            }))
        };
        if !keeps {
            let Some(mut mixed) = Mixed::draw(&self.source, part, painter, &is_needed)? else {
                return Ok(None);
            };
            mixed.change_colours(doc.adjust);
            return pixels(mixed.cover(&over, 0..all, &mosaics, painter, &is_needed)?);
        }
        let mixed = match self.kept(part) {
            Some(mixed) => mixed,
            None => {
                let mixed = Mixed::draw(&self.source, part, painter, &is_needed)?;
                let Some(mixed) = mixed.map(Arc::new) else {
                    return Ok(None);
                };
                let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
                let old = kept.replace((*part, mixed.clone()));
                drop(kept);
                // Out of the lock, for which the UI thread may be waiting.
                drop(old);
                mixed
            }
        };
        let mut below = self.below.lock().unwrap_or_else(PoisonError::into_inner);
        let is_same = |below: &&mut Below| below.part == *part && below.adjust == doc.adjust;
        // The lowest object that is not as it was the last time. All those over it have to be drawn again.
        let first = match below.as_mut().filter(is_same) {
            Some(below) => {
                let pairs = below.last.iter().zip(&doc.objects);
                pairs.take_while(|(old, new)| old == new).count()
            }
            None => 0,
        };
        let is_right = |below: &&mut Below| below.objects == first;
        if below.as_mut().filter(is_same).filter(is_right).is_none() {
            let mut mixed = mixed.with_colours(doc.adjust)?;
            if first > 0 {
                let covered = mixed.cover(&over, 0..first, &mosaics, painter, &is_needed)?;
                let Some(covered) = covered else {
                    return Ok(None);
                };
                mixed = covered;
            }
            *below = Some(Below {
                part: *part,
                adjust: doc.adjust,
                objects: first,
                last: doc.objects[..first].to_vec(),
                mixed,
            });
        }
        let Some(below) = &mut *below else {
            return Ok(None);
        };
        let mixed = below
            .mixed
            .with(&over, first..all, &mosaics, painter, &is_needed)?;
        below.last.clone_from(&doc.objects);
        pixels(mixed)
    }
}
