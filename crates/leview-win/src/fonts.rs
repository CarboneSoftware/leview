//! The fonts that the user has, and where each letter of a text goes with them (FR-14). DirectWrite chooses another font
//! for what one does not have, such as an emoji.

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::mem::ManuallyDrop;
use std::ops::Range;
use std::slice;
use std::sync::{Mutex, PoisonError};

use leview_core::edit::Text;
use leview_core::glyphs::Run;
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_GLYPH_RUN,
    DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_GRID_FIT_MODE_DEFAULT, DWRITE_HIT_TEST_METRICS,
    DWRITE_LINE_METRICS, DWRITE_MATRIX, DWRITE_MEASURING_MODE, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC, DWRITE_STRIKETHROUGH,
    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE, DWRITE_TEXT_METRICS, DWRITE_TEXTURE_ALIASED_1x1,
    DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, IDWriteFactory,
    IDWriteFactory3, IDWriteFactory6, IDWriteFontCollection, IDWriteFontCollection1,
    IDWriteFontFace, IDWriteFontFamily, IDWriteInlineObject, IDWriteLocalizedStrings,
    IDWritePixelSnapping_Impl, IDWriteTextLayout, IDWriteTextRenderer, IDWriteTextRenderer_Impl,
};
use windows::core::{BOOL, HSTRING, IUnknown, Interface, Ref, implement};

use crate::letters::{Letters, OwnFonts, count_files, factory};

/// For DirectWrite, a line that is never cut.
const ENDLESS: f32 = 1e7;
/// `LOCALE_NAME_MAX_LENGTH` of `winnt.h`.
const LOCALE_LENGTH: usize = 85;

/// The fonts of Windows. Making it takes some milliseconds, and the first text that uses a font reads its file. So none of
/// this is for the UI thread, but for asking a [`Layout`] that is already made.
pub struct Fonts {
    factory: IDWriteFactory6,
    collection: IDWriteFontCollection,
    locale: HSTRING,
    /// Those that were used.
    own: Mutex<OwnFonts>,
    /// Those of Windows that [`Self::warm`] keeps open.
    warm: Mutex<Vec<IDWriteFontFace>>,
}

// SAFETY: they are of the shared factory of DirectWrite, whose objects can be used by any thread.
unsafe impl Send for Fonts {}
// SAFETY: nothing changes in them once they are made, but for those with a lock, which one thread uses at a time.
unsafe impl Sync for Fonts {}

/// A font that the user can choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    /// It has the letters of its own name. Those with only symbols do not.
    pub is_legible: bool,
}

impl Fonts {
    pub fn new() -> io::Result<Self> {
        let factory = factory()?;
        let mut collection = None;
        // SAFETY: the place is ours. Those that would have to be downloaded are left out.
        unsafe {
            let factory: &IDWriteFactory3 = &factory;
            factory.GetSystemFontCollection(false, &mut collection, false)?;
        }
        let mut locale = [0; LOCALE_LENGTH];
        // SAFETY: Windows gets the length with the slice. It counts the zero at the end.
        let length = unsafe { GetUserDefaultLocaleName(&mut locale) };
        let locale = &locale[..(length as usize).saturating_sub(1)];
        Ok(Self {
            factory,
            collection: collection.ok_or(io::ErrorKind::NotFound)?.into(),
            locale: HSTRING::from_wide(locale),
            own: Mutex::new(OwnFonts::new()?),
            warm: Mutex::default(),
        })
    }

    /// All of them, by their names in the language of Windows. It looks into every font, which takes a while.
    pub fn families(&self) -> Vec<Family> {
        // SAFETY: it only counts.
        let count = unsafe { self.collection.GetFontFamilyCount() };
        // One that is taken away meanwhile, or that is broken or cannot be lent to a worker, is left out.
        let mut families: Vec<_> = (0..count)
            .filter_map(|place| self.family(place).ok())
            .collect();
        families.sort_by_cached_key(|family| (family.name.to_lowercase(), family.name.clone()));
        families.dedup_by(|one, other| one.name == other.name);
        families
    }

    fn family(&self, place: u32) -> io::Result<Family> {
        // SAFETY: Windows checks the place. Nothing here takes memory of ours.
        unsafe {
            let family: IDWriteFontFamily = self.collection.GetFontFamily(place)?;
            let name = self.name(&family.GetFamilyNames()?)?;
            let font = family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?;
            let has = |letter: char| {
                font.HasCharacter(letter.into())
                    .is_ok_and(|has| has.as_bool())
            };
            for (weight, style) in [
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL),
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC),
                (DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL),
                (DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_ITALIC),
            ] {
                let stretch = DWRITE_FONT_STRETCH_NORMAL;
                let face = family
                    .GetFirstMatchingFont(weight, stretch, style)?
                    .CreateFontFace()?;
                if count_files(&face)? != 1 {
                    return Err(io::ErrorKind::Unsupported.into());
                }
            }
            let is_legible = !font.IsSymbolFont().as_bool() && name.chars().all(has);
            Ok(Family { name, is_legible })
        }
    }

    fn name(&self, names: &IDWriteLocalizedStrings) -> io::Result<String> {
        let mut place = 0;
        let mut exists = BOOL(0);
        // SAFETY: the texts end with zero, and there is room for as many letters as Windows says and a zero.
        unsafe {
            for locale in [&self.locale, &HSTRING::from("en-us")] {
                names.FindLocaleName(locale, &mut place, &mut exists)?;
                if exists.as_bool() {
                    break;
                }
                place = 0;
            }
            let mut name = vec![0; names.GetStringLength(place)? as usize + 1];
            names.GetString(place, &mut name)?;
            name.pop();
            String::from_utf16(&name).map_err(io::Error::other)
        }
    }

    /// Works out where each letter goes. `text.extent` does not count.
    pub fn lay_out(&self, text: &Text) -> io::Result<Layout> {
        let units: Vec<u16> = text.content.encode_utf16().collect();
        let weight = if text.is_bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let style = if text.is_italic {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };
        let room = text.room();
        let width = text.width.map(|width| (width - 2.0 * room[0]).max(1.0));
        // SAFETY: the texts live until the calls return, and those that need it end with zero.
        let layout = unsafe {
            let factory: &IDWriteFactory = &self.factory;
            let format = factory.CreateTextFormat(
                &HSTRING::from(&text.font),
                &self.collection,
                weight,
                style,
                DWRITE_FONT_STRETCH_NORMAL,
                text.size as f32,
                &self.locale,
            )?;
            format.SetWordWrapping(if width.is_some() {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let width = width.map_or(ENDLESS, |width| width as f32);
            factory.CreateTextLayout(&units, &format, width, ENDLESS)?
        };
        let layout = Layout {
            layout,
            content: text.content.clone(),
            room,
            width: text.width,
            lines: Vec::new(),
            starts: Vec::new(),
        };
        layout.work_out()
    }
}

impl Fonts {
    /// The letters of a text, ready to be drawn as in the file.
    pub fn letters(&self, text: &Text) -> io::Result<Letters> {
        let letters = self.lay_out(text)?.letters()?;
        let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        own.own(&letters)
    }

    /// Reads what is needed to show the name of a font in itself, and keeps it open. The interface asks the same factory for
    /// it afterwards.
    pub fn warm(&self, family: &str) -> io::Result<()> {
        let text = Text {
            content: family.to_owned(),
            font: family.to_owned(),
            size: 16,
            is_bold: false,
            is_italic: false,
            colour: 0,
            width: None,
            extent: [0.0; 2],
        };
        let letters = self.lay_out(&text)?.letters()?;
        for run in &letters.runs {
            let mut glyphs = DWRITE_GLYPH_RUN {
                fontFace: ManuallyDrop::new(Some(letters.faces[run.face].clone())),
                fontEmSize: run.size,
                glyphCount: run.ids.len() as u32,
                glyphIndices: run.ids.as_ptr(),
                glyphAdvances: run.advances.as_ptr(),
                ..Default::default()
            };
            // SAFETY: the lists have as many letters as the run says, and live until the end.
            let drawn = unsafe {
                let drawn = self.factory.CreateGlyphRunAnalysis(
                    &glyphs,
                    None,
                    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                    DWRITE_MEASURING_MODE_NATURAL,
                    DWRITE_GRID_FIT_MODE_DEFAULT,
                    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                    0.0,
                    0.0,
                );
                // It reads the forms of the letters.
                let drawn =
                    drawn.and_then(|drawn| drawn.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1));
                ManuallyDrop::drop(&mut glyphs.fontFace);
                drawn
            };
            drawn?;
        }
        // GPUI looks for the font by another way, which could give another file.
        let collection: IDWriteFontCollection1 = self.collection.cast()?;
        // SAFETY: the name lives until the call returns, and Windows checks the place.
        let found = unsafe {
            let fonts = collection.GetFontSet()?.GetMatchingFonts(
                &HSTRING::from(family),
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?;
            if fonts.GetFontCount() > 0 {
                let face = fonts.GetFontFaceReference(0)?.CreateFontFace()?;
                Some(face.cast()?)
            } else {
                None
            }
        };
        let mut warm = self.warm.lock().unwrap_or_else(PoisonError::into_inner);
        warm.extend(letters.faces.into_iter().chain(found));
        Ok(())
    }
}

/// A line as it is seen, which may end where the user has not cut it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Its part of the text, without the break at its end.
    pub range: Range<usize>,
    /// The furthest that the cursor goes in it. In a line that is cut without a break, the end is already the beginning of
    /// the next one, so it is before its last letter, which is almost always a space.
    pub last: usize,
}

/// A text with each letter in its place. Positions are bytes of the text, and points are from the corner of its frame. All of
/// it is worked out when it is made, so asking it anything reads no font.
pub struct Layout {
    layout: IDWriteTextLayout,
    content: String,
    room: [f64; 2],
    width: Option<f64>,
    lines: Vec<Line>,
    /// Where each line starts for Windows, which counts in UTF-16 units.
    starts: Vec<u32>,
}

// SAFETY: it is of the shared factory of DirectWrite. It never changes, and one thread uses it at a time.
unsafe impl Send for Layout {}

impl Layout {
    /// Works out the lines, for which DirectWrite otherwise waits until somebody asks.
    fn work_out(mut self) -> io::Result<Self> {
        self.extent()?;
        self.find_lines()?;
        self.caret(self.content.len())?;
        self.at([0.0; 2])?;
        self.areas(0..self.content.len())?;
        Ok(self)
    }

    /// What the text takes, with the room around it.
    pub fn extent(&self) -> io::Result<[f64; 2]> {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: the place is ours.
        unsafe { self.layout.GetMetrics(&mut metrics)? };
        // Its end has more room, so that the cursor is not on the frame.
        let width = f64::from(metrics.widthIncludingTrailingWhitespace) + 3.0 * self.room[0];
        Ok([
            self.width.unwrap_or(width),
            f64::from(metrics.height) + 2.0 * self.room[1],
        ])
    }

    /// The letters, with the fonts of Windows.
    pub fn letters(&self) -> io::Result<Letters> {
        let letters = RefCell::<Letters>::default();
        let collector: IDWriteTextRenderer = Collector.into();
        let [across, down] = self.room.map(|side| side as f32);
        // SAFETY: the context is a place of ours that lives until the call returns, and only `Collector` uses it.
        unsafe {
            let context = (&raw const letters).cast();
            self.layout.Draw(Some(context), &collector, across, down)?;
        }
        Ok(letters.into_inner())
    }

    /// The last line that begins at a position or before it, and where it begins, also for Windows.
    fn line_at(&self, is_before: impl Fn(usize, u32) -> bool) -> Option<(&Line, u32)> {
        let lines = self.lines.iter().zip(&self.starts);
        let count = {
            let (mut first, mut last) = (0, lines.len());
            while first < last {
                let middle = usize::midpoint(first, last);
                if is_before(self.lines[middle].range.start, self.starts[middle]) {
                    first = middle + 1;
                } else {
                    last = middle;
                }
            }
            first
        };
        let place = count.checked_sub(1)?;
        Some((self.lines.get(place)?, *self.starts.get(place)?))
    }

    fn units(&self, position: usize) -> u32 {
        let position = self
            .content
            .floor_char_boundary(position.min(self.content.len()));
        let line = self.line_at(|start, _| start <= position);
        let (start, units) = line.map_or((0, 0), |(line, units)| (line.range.start, units));
        units + self.content[start..position].encode_utf16().count() as u32
    }

    fn position(&self, units: u32) -> usize {
        let line = self.line_at(|_, start| start <= units);
        let (start, mut count) = line.map_or((0, 0), |(line, units)| (line.range.start, units));
        for (place, letter) in self.content[start..].char_indices() {
            if count >= units {
                return start + place;
            }
            count += letter.len_utf16() as u32;
        }
        self.content.len()
    }

    /// The top of the cursor at a position, and how high it is.
    pub fn caret(&self, position: usize) -> io::Result<([f64; 2], f64)> {
        let mut at = [0.0_f32; 2];
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        let [x, y] = &mut at;
        // SAFETY: the places are ours.
        unsafe {
            let units = self.units(position);
            self.layout
                .HitTestTextPosition(units, false, x, y, &mut metrics)?;
        }
        let top = [0, 1].map(|axis| f64::from(at[axis]) + self.room[axis]);
        Ok((top, metrics.height.into()))
    }

    /// The position that is nearest to a point.
    pub fn at(&self, [x, y]: [f64; 2]) -> io::Result<usize> {
        let mut is_after = BOOL(0);
        let mut is_inside = BOOL(0);
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: the places are ours.
        unsafe {
            self.layout.HitTestPoint(
                (x - self.room[0]) as f32,
                (y - self.room[1]) as f32,
                &mut is_after,
                &mut is_inside,
                &mut metrics,
            )?;
        }
        let after = if is_after.as_bool() {
            metrics.length
        } else {
            0
        };
        let position = self.position(metrics.textPosition + after);
        // After the last letter of a line is before its break, and not at the beginning of the next one.
        let line = self.line_at(|_, start| start <= metrics.textPosition);
        Ok(line.map_or(position, |(line, _)| position.min(line.last)))
    }

    /// Where a part of the text is: left, top, width and height of each piece.
    pub fn areas(&self, range: Range<usize>) -> io::Result<Vec<[f64; 4]>> {
        let (start, end) = (self.units(range.start), self.units(range.end));
        if start == end {
            return Ok(Vec::new());
        }
        // Each line may have several pieces, if it goes in both directions.
        let mut areas = vec![DWRITE_HIT_TEST_METRICS::default(); 16];
        let mut count = 0;
        let [across, down] = self.room.map(|side| side as f32);
        loop {
            // SAFETY: Windows gets how many there is room for with the slice.
            let result = unsafe {
                self.layout.HitTestTextRange(
                    start,
                    end - start,
                    across,
                    down,
                    Some(&mut areas),
                    &mut count,
                )
            };
            match result {
                Err(_) if count as usize > areas.len() => {
                    areas.resize(count as usize, DWRITE_HIT_TEST_METRICS::default());
                }
                result => break result?,
            }
        }
        areas.truncate(count as usize);
        Ok(areas
            .into_iter()
            .map(|area| [area.left, area.top, area.width, area.height].map(f64::from))
            .collect())
    }

    /// The lines as they are seen.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    fn find_lines(&mut self) -> io::Result<()> {
        let mut metrics = vec![DWRITE_LINE_METRICS::default(); 16];
        let mut count = 0;
        loop {
            // SAFETY: Windows gets how many there is room for with the slice.
            let result = unsafe { self.layout.GetLineMetrics(Some(&mut metrics), &mut count) };
            match result {
                Err(_) if count as usize > metrics.len() => {
                    metrics.resize(count as usize, DWRITE_LINE_METRICS::default());
                }
                result => break result?,
            }
        }
        // Once through the text, which can be long.
        let mut letters = self.content.char_indices().peekable();
        let mut units = 0;
        let mut go_to = |end: u32| {
            while units < end
                && let Some((_, letter)) = letters.next()
            {
                units += letter.len_utf16() as u32;
            }
            letters
                .peek()
                .map_or(self.content.len(), |(place, _)| *place)
        };
        let (mut start, mut start_units) = (0, 0);
        for line in &metrics[..count as usize] {
            let end_units = start_units + line.length;
            let end = go_to(end_units - line.newlineLength);
            let is_cut = line.newlineLength == 0 && end < self.content.len();
            let letter = self.content[start..end].chars().next_back();
            let back = letter.filter(|_| is_cut).map_or(0, char::len_utf8);
            self.lines.push(Line {
                range: start..end,
                last: end - back,
            });
            self.starts.push(start_units);
            (start, start_units) = (go_to(end_units), end_units);
        }
        Ok(())
    }
}

/// Gets the letters from DirectWrite, in the `RefCell<Letters>` that is its context.
#[implement(IDWriteTextRenderer)]
struct Collector;

impl IDWritePixelSnapping_Impl for Collector_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> windows::core::Result<BOOL> {
        // A text is drawn with any size, and its letters stay where they are.
        Ok(BOOL(1))
    }

    fn GetCurrentTransform(
        &self,
        _: *const c_void,
        transform: *mut DWRITE_MATRIX,
    ) -> windows::core::Result<()> {
        let nothing = DWRITE_MATRIX {
            m11: 1.0,
            m22: 1.0,
            ..Default::default()
        };
        // SAFETY: DirectWrite gives a place for it.
        unsafe { transform.write(nothing) };
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: *const c_void) -> windows::core::Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Collector_Impl {
    fn DrawGlyphRun(
        &self,
        context: *const c_void,
        x: f32,
        y: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        // SAFETY: the context is that of `Layout::letters`, and DirectWrite gives lists as long as it says. The offsets
        // may be missing.
        unsafe {
            let letters = &*context.cast::<RefCell<Letters>>();
            let run = &*run;
            let count = run.glyphCount as usize;
            let Some(face) = ManuallyDrop::into_inner(run.fontFace.clone()) else {
                return Ok(());
            };
            if count == 0 {
                return Ok(());
            }
            let offsets = if run.glyphOffsets.is_null() {
                vec![[0.0; 2]; count]
            } else {
                slice::from_raw_parts(run.glyphOffsets, count)
                    .iter()
                    .map(|offset| [offset.advanceOffset, offset.ascenderOffset])
                    .collect()
            };
            let mut letters = letters.borrow_mut();
            let is_same = |other: &IDWriteFontFace| other.as_raw() == face.as_raw();
            let place = letters.faces.iter().position(is_same);
            let place = place.unwrap_or_else(|| {
                letters.faces.push(face);
                letters.faces.len() - 1
            });
            letters.runs.push(Run {
                face: place,
                size: run.fontEmSize,
                at: [x, y],
                level: run.bidiLevel,
                is_sideways: run.isSideways.as_bool(),
                ids: slice::from_raw_parts(run.glyphIndices, count).to_vec(),
                advances: slice::from_raw_parts(run.glyphAdvances, count).to_vec(),
                offsets,
            });
        }
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(content: &str) -> Text {
        Text {
            content: content.to_owned(),
            font: "Segoe UI".to_owned(),
            size: 40,
            is_bold: false,
            is_italic: false,
            colour: 0,
            width: None,
            extent: [0.0; 2],
        }
    }

    #[test]
    fn every_font_has_a_name_and_is_there_once() {
        let families = Fonts::new().unwrap().families();
        let arial = families.iter().find(|family| family.name == "Arial");
        assert!(arial.unwrap().is_legible);
        // The one of the symbols of Windows itself.
        let symbols = families.iter().find(|family| family.name == "Wingdings");
        assert!(symbols.is_none_or(|family| !family.is_legible));
        let mut names: Vec<_> = families.iter().map(|family| &family.name).collect();
        assert!(names.iter().all(|name| !name.is_empty()));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), families.len());
    }

    #[test]
    fn the_cursor_goes_where_the_letters_are() {
        let content = "Ñandú 🙂\nab\n";
        let layout = Fonts::new().unwrap().lay_out(&text(content)).unwrap();
        let lines: Vec<_> = layout
            .lines()
            .iter()
            .map(|line| content[line.range.clone()].to_owned())
            .collect();
        assert_eq!(lines, ["Ñandú 🙂", "ab", ""]);
        let caret = |position| layout.caret(position).unwrap();
        let ([left, top], height) = caret(0);
        assert!(left > 0.0 && top > 0.0 && height > 40.0);
        // Each letter goes further on, and each line further down.
        assert!(caret(2).0[0] > left && caret(7).0[0] > caret(2).0[0]);
        let end = content.len();
        assert_eq!(caret(end).0[0], left);
        assert!((caret(end).0[1] - top - 2.0 * height).abs() < 0.1);
        let [width, all] = layout.extent().unwrap();
        assert!(all > 3.0 * height && width > caret(13).0[0]);
        // The way back, also from beside a line, which never gives the next one.
        for position in [0, 2, 8, 12, 13, 14, end] {
            let ([x, y], height) = caret(position);
            assert_eq!(layout.at([x, y + height / 2.0]).unwrap(), position);
        }
        assert_eq!(layout.at([9e4, top + 5.0]).unwrap(), 12);
        assert_eq!(layout.at([-50.0, top + height * 1.5]).unwrap(), 13);
        assert_eq!(layout.at([9e4, 9e4]).unwrap(), end);
        // What is selected in two lines has two pieces.
        assert_eq!(layout.areas(2..14).unwrap().len(), 2);
        assert!(layout.areas(2..2).unwrap().is_empty());
        let one = layout.areas(0..2).unwrap()[0];
        assert!((one[0] - left).abs() < 0.1 && (one[0] + one[2] - caret(2).0[0]).abs() < 0.1);
    }

    /// Lines of different lengths that are cut by the width, and one of its own.
    #[test]
    fn beyond_the_end_of_a_line_that_is_cut_is_still_that_line() {
        let fonts = Fonts::new().unwrap();
        let mut text = text("ab largísima cd\nfin");
        let whole = fonts.lay_out(&text).unwrap();
        let [x, _] = whole.caret("ab largísima".len()).unwrap().0;
        text.width = Some(x + 20.0);
        // Only the long word fits beside nothing.
        text.content = "ab larguísimas cd\nfin".to_owned();
        let layout = fonts.lay_out(&text).unwrap();
        let lines = layout.lines();
        assert!(lines.len() >= 3, "{lines:?}");
        for (number, line) in lines.iter().enumerate() {
            let ([_, top], height) = layout.caret(line.range.start).unwrap();
            let middle = top + height / 2.0;
            assert_eq!(layout.at([-90.0, middle]).unwrap(), line.range.start);
            let end = layout.at([9e4, middle]).unwrap();
            assert_eq!(end, line.last, "{number}");
            // The cursor is drawn in the same line.
            assert_eq!(layout.caret(end).unwrap().0[1], top, "{number}");
        }
        let cut = &lines[0];
        assert_eq!(cut.last + 1, cut.range.end);
        let last = &lines[lines.len() - 1];
        assert_eq!(
            (last.last, last.range.end),
            (text.content.len(), text.content.len())
        );
    }

    /// Every position goes to Windows and comes back, also when the text has many lines, letters of two units and breaks.
    #[test]
    fn a_long_text_has_every_position_in_its_line() {
        let fonts = Fonts::new().unwrap();
        let mut text = text(&"Ñandú 🙂 a👩‍👩‍👧\n\nprimera mañana de sol\n".repeat(60));
        for width in [None, Some(300.0)] {
            text.width = width;
            let layout = fonts.lay_out(&text).unwrap();
            let mut units = 0;
            for (position, letter) in text.content.char_indices() {
                assert_eq!(layout.units(position), units, "{position}");
                assert_eq!(layout.position(units), position);
                units += letter.len_utf16() as u32;
            }
            assert_eq!(layout.position(units), text.content.len());
            let lines = layout.lines();
            assert!(lines.len() > if width.is_some() { 240 } else { 180 });
            for pair in lines.windows(2) {
                let between = &text.content[pair[0].range.end..pair[1].range.start];
                assert!(between.is_empty() || between == "\n");
                assert_eq!(between.is_empty(), pair[0].last < pair[0].range.end);
            }
            assert_eq!(lines[0].range.start, 0);
            assert_eq!(lines[lines.len() - 1].range.end, text.content.len());
        }
    }

    #[test]
    fn a_font_is_warmed_and_its_letters_say_where_they_paint() {
        let fonts = Fonts::new().unwrap();
        fonts.warm("Arial").unwrap();
        assert!(!fonts.warm.lock().unwrap().is_empty());
        let mut two = text("Ñandú 🙂\nעברית");
        two.extent = [0.0; 2];
        let areas = fonts.letters(&two).unwrap().areas();
        assert!(areas.len() >= 3);
        let extent = fonts.lay_out(&two).unwrap().extent().unwrap();
        let most = areas.iter().map(|area| area[2]).fold(0.0, f64::max);
        assert!(most > extent[0] - 40.0 && areas.iter().all(|area| area[0] < area[2]));
    }

    #[test]
    fn an_emoji_is_of_another_font_and_the_width_cuts_the_lines() {
        let fonts = Fonts::new().unwrap();
        let letters = fonts.letters(&text("a🙂")).unwrap();
        assert_eq!((letters.faces.len(), letters.runs.len()), (2, 2));
        let empty = fonts.lay_out(&text("")).unwrap();
        assert!(empty.letters().unwrap().runs.is_empty());
        assert_eq!(empty.lines().len(), 1);
        assert!(empty.caret(0).unwrap().1 > 40.0);
        let mut narrow = text("uno dos tres");
        let [whole, one] = fonts.lay_out(&narrow).unwrap().extent().unwrap();
        narrow.width = Some(whole * 0.7);
        let layout = fonts.lay_out(&narrow).unwrap();
        let [width, two] = layout.extent().unwrap();
        assert!(width == whole * 0.7 && two > one * 1.5);
        assert_eq!(layout.lines().len(), 2);
        // A font that does not exist is another one.
        narrow.font = "There is no such font".to_owned();
        assert!(!fonts.letters(&narrow).unwrap().runs.is_empty());
    }
}
