//! Letters that are ready to be drawn: which ones they are, of which fonts, and where each one goes.
//!
//! The fonts that the user has are part of Windows, which reads them for every program. In the UI process only DirectWrite
//! looks into them, as it already does for the interface. The process that saves is in a sandbox where Windows gives no fonts, so it gets a copy of the files of
//! those that it needs, and there DirectWrite reads them again. No font of an image is ever used.

use std::io;
use std::os::windows::io::{AsHandle, BorrowedHandle};
use std::{ptr, slice};

use leview_core::glyphs::{FaceKey, Lettering, Run};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_AXIS_TAG, DWRITE_FONT_AXIS_VALUE,
    DWRITE_FONT_SIMULATIONS, DWriteCreateFactory, IDWriteFactory3, IDWriteFactory6,
    IDWriteFontFace, IDWriteFontFace5, IDWriteFontFile, IDWriteFontFileLoader,
    IDWriteInMemoryFontFileLoader,
};
use windows::core::Interface;

use crate::shm::{Lent, Section};

/// The letters of one text.
#[derive(Default)]
pub struct Letters {
    pub(crate) faces: Vec<IDWriteFontFace>,
    pub(crate) runs: Vec<Run>,
}

// SAFETY: the fonts are of the shared factory of DirectWrite, whose objects can be used by any thread.
unsafe impl Send for Letters {}
// SAFETY: nothing changes in them once they are made.
unsafe impl Sync for Letters {}

impl Letters {
    /// The places out of which they paint nothing, from the corner of the text: left, top, right and bottom of each run.
    pub fn areas(&self) -> Vec<[f64; 4]> {
        let area = |run: &Run| {
            // A letter may go out of its place, but not this much.
            let more = f64::from(run.size) * 2.0;
            let [x, y] = run.at.map(f64::from);
            let length: f64 = run.advances.iter().copied().map(f64::from).sum();
            let end = if run.level % 2 == 1 {
                x - length
            } else {
                x + length
            };
            [x.min(end) - more, y - more, x.max(end) + more, y + more]
        };
        self.runs.iter().map(area).collect()
    }
}

/// The files of fonts that a worker is lent.
pub struct FontFile {
    section: Section,
    length: usize,
}

impl FontFile {
    pub fn length(&self) -> usize {
        self.length
    }

    pub fn section(&self) -> &Section {
        &self.section
    }
}

impl AsHandle for FontFile {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.section.as_handle()
    }
}

pub(crate) fn factory() -> io::Result<IDWriteFactory6> {
    // SAFETY: it takes no memory of ours.
    Ok(unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? })
}

/// What tells a file from the others: who reads it, and by which name.
type FileKey = (usize, Vec<u8>);

/// Gets texts ready for another process.
#[derive(Default)]
pub struct Packer {
    lettering: Lettering,
    keys: Vec<FileKey>,
    files: Vec<FontFile>,
}

impl Packer {
    pub fn add(&mut self, object: u32, letters: &Letters) -> io::Result<()> {
        let faces = letters.faces.iter().map(|face| self.face(face));
        let places = faces.collect::<io::Result<Vec<_>>>()?;
        let runs = letters.runs.iter().map(|run| Run {
            face: places[run.face],
            ..run.clone()
        });
        self.lettering.texts.push((object, runs.collect()));
        Ok(())
    }

    /// The files go by the places that the faces say.
    pub fn finish(self) -> (Lettering, Vec<FontFile>) {
        (self.lettering, self.files)
    }

    fn face(&mut self, face: &IDWriteFontFace) -> io::Result<usize> {
        let key = key_of(face, |file| {
            let name = FileName::of(file)?;
            if let Some(place) = self.keys.iter().position(|key| *key == name.key) {
                return Ok(place);
            }
            self.files.push(name.read(|bytes| {
                Ok(FontFile {
                    section: Section::of(bytes)?,
                    length: bytes.len(),
                })
            })?);
            self.keys.push(name.key);
            Ok(self.files.len() - 1)
        })?;
        let faces = &mut self.lettering.faces;
        let place = faces.iter().position(|other| *other == key);
        Ok(place.unwrap_or_else(|| {
            faces.push(key);
            faces.len() - 1
        }))
    }
}

/// How many files a font is made of. Only those of one can be lent.
pub(crate) fn count_files(face: &IDWriteFontFace) -> io::Result<u32> {
    let mut count = 0;
    // SAFETY: the place is ours. Without another one, it only counts.
    unsafe { face.GetFiles(&mut count, None)? };
    Ok(count)
}

/// What a font is. `place` says which one its file is in a list.
fn key_of(
    face: &IDWriteFontFace,
    place: impl FnOnce(&IDWriteFontFile) -> io::Result<usize>,
) -> io::Result<FaceKey> {
    let mut count = count_files(face)?;
    if count != 1 {
        let error = io::Error::new(io::ErrorKind::Unsupported, "a font with several files");
        return Err(error);
    }
    let mut file = None;
    // SAFETY: the places are ours, and there is room for as many as `count` says, which is one.
    let (file, index, simulations) = unsafe {
        face.GetFiles(&mut count, Some(&mut file))?;
        (file, face.GetIndex(), face.GetSimulations().0)
    };
    Ok(FaceKey {
        file: place(&file.ok_or(io::ErrorKind::NotFound)?)?,
        index,
        simulations,
        axes: axes(face)?,
    })
}

/// How DirectWrite finds a file.
struct FileName {
    loader: IDWriteFontFileLoader,
    key: FileKey,
}

impl FileName {
    fn of(file: &IDWriteFontFile) -> io::Result<Self> {
        let mut start = ptr::null_mut();
        let mut length = 0;
        // SAFETY: the places are ours. The name belongs to the file, and it is copied before the file goes away.
        unsafe {
            file.GetReferenceKey(&mut start, &mut length)?;
            let loader = file.GetLoader()?;
            let name = slice::from_raw_parts(start.cast::<u8>(), length as usize);
            let key = (loader.as_raw() as usize, name.to_vec());
            Ok(Self { loader, key })
        }
    }

    /// Gives all the bytes of the file to `read`.
    fn read<T>(&self, read: impl FnOnce(&[u8]) -> io::Result<T>) -> io::Result<T> {
        let (_, name) = &self.key;
        // SAFETY: the name has as many bytes as it says. The bytes of the file are there until they are released, and
        // `read` keeps none of them.
        unsafe {
            let stream = self
                .loader
                .CreateStreamFromKey(name.as_ptr().cast(), name.len() as u32)?;
            let size = stream.GetFileSize()?;
            let mut start = ptr::null_mut();
            let mut context = ptr::null_mut();
            stream.ReadFileFragment(&mut start, 0, size, &mut context)?;
            let result = read(slice::from_raw_parts(start.cast::<u8>(), size as usize));
            stream.ReleaseFileFragment(context);
            result
        }
    }
}

/// Those of a font that has several weights in one. Any other one has none.
fn axes(face: &IDWriteFontFace) -> io::Result<Vec<(u32, f32)>> {
    let face: IDWriteFontFace5 = face.cast()?;
    // SAFETY: there is room for as many as it says.
    unsafe {
        if !face.HasVariations().as_bool() {
            return Ok(Vec::new());
        }
        let count = face.GetFontAxisValueCount() as usize;
        let mut values = vec![DWRITE_FONT_AXIS_VALUE::default(); count];
        face.GetFontAxisValues(&mut values)?;
        Ok(values
            .into_iter()
            .map(|axis| (axis.axisTag.0, axis.value))
            .collect())
    }
}

/// Fonts of our own, read from the bytes of their files. What DirectWrite keeps of the fonts of Windows for every program
/// may draw a letter a little differently, so the preview does not use those either: it draws with these, as the file does.
pub struct OwnFonts {
    factory: IDWriteFactory6,
    loader: IDWriteInMemoryFontFileLoader,
    /// The files that came from Windows, by what they are there.
    keys: Vec<FileKey>,
    files: Vec<IDWriteFontFile>,
    faces: Vec<(FaceKey, IDWriteFontFace)>,
}

// SAFETY: they are of the shared factory of DirectWrite, whose objects can be used by any thread.
unsafe impl Send for OwnFonts {}

impl OwnFonts {
    /// None yet.
    pub fn new() -> io::Result<Self> {
        let factory = factory()?;
        // SAFETY: the loader is registered while this value lives.
        let loader = unsafe {
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            loader
        };
        Ok(Self {
            factory,
            loader,
            keys: Vec::new(),
            files: Vec::new(),
            faces: Vec::new(),
        })
    }

    /// In a worker, those that it was lent.
    pub fn lent(files: &[Lent], keys: &[FaceKey]) -> io::Result<Self> {
        let mut fonts = Self::new()?;
        for file in files {
            let file = fonts.file(file.bytes())?;
            fonts.files.push(file);
        }
        for key in keys {
            let face = fonts.face(key)?;
            fonts.faces.push((key.clone(), face));
        }
        Ok(fonts)
    }

    /// The same letters with fonts of our own. Those that are not here yet are copied from Windows.
    pub fn own(&mut self, letters: &Letters) -> io::Result<Letters> {
        let faces = letters.faces.iter().map(|face| {
            let key = key_of(face, |file| {
                let name = FileName::of(file)?;
                if let Some(place) = self.keys.iter().position(|key| *key == name.key) {
                    return Ok(place);
                }
                let own = name.read(|bytes| self.file(bytes))?;
                self.keys.push(name.key);
                self.files.push(own);
                Ok(self.files.len() - 1)
            })?;
            if let Some((_, face)) = self.faces.iter().find(|(other, _)| *other == key) {
                return Ok(face.clone());
            }
            let face = self.face(&key)?;
            self.faces.push((key, face.clone()));
            Ok(face)
        });
        Ok(Letters {
            faces: faces.collect::<io::Result<_>>()?,
            runs: letters.runs.clone(),
        })
    }

    fn file(&self, bytes: &[u8]) -> io::Result<IDWriteFontFile> {
        let length = u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::FileTooLarge)?;
        // SAFETY: without an owner, DirectWrite copies the bytes before it returns.
        Ok(unsafe {
            self.loader.CreateInMemoryFontFileReference(
                &self.factory,
                bytes.as_ptr().cast(),
                length,
                None,
            )?
        })
    }

    fn face(&self, key: &FaceKey) -> io::Result<IDWriteFontFace> {
        let file = self
            .files
            .get(key.file)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let simulations = DWRITE_FONT_SIMULATIONS(key.simulations);
        let axes = key.axes.iter().map(|(tag, value)| DWRITE_FONT_AXIS_VALUE {
            axisTag: DWRITE_FONT_AXIS_TAG(*tag),
            value: *value,
        });
        let axes: Vec<_> = axes.collect();
        // SAFETY: the values live until the calls return.
        unsafe {
            if axes.is_empty() {
                let factory: &IDWriteFactory3 = &self.factory;
                let face = factory.CreateFontFaceReference(file, key.index, simulations)?;
                Ok(face.CreateFontFace()?.cast()?)
            } else {
                let font = self.factory.CreateFontResource(file, key.index)?;
                Ok(font.CreateFontFace(simulations, &axes)?.cast()?)
            }
        }
    }

    /// The letters of a text, as [`Packer::add`] got them.
    pub fn letters(&self, runs: Vec<Run>) -> io::Result<Letters> {
        let is_right = |run: &Run| run.is_whole() && run.face < self.faces.len();
        if !runs.iter().all(is_right) {
            let error = io::Error::new(io::ErrorKind::InvalidInput, "letters are missing");
            return Err(error);
        }
        Ok(Letters {
            faces: self.faces.iter().map(|(_, face)| face.clone()).collect(),
            runs,
        })
    }
}

impl Drop for OwnFonts {
    fn drop(&mut self) {
        // SAFETY: it was registered in `new`. Letters that are still used keep what they need of it.
        let _ = unsafe { self.factory.UnregisterFontFileLoader(&self.loader) };
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::IntoRawHandle;

    use leview_core::edit::{Affine, Text};
    use leview_core::ipc::HandleValue;

    use super::*;
    use crate::drawing::{Form, Mark, Painter, Target};
    use crate::fonts::Fonts;

    fn drawn(painter: &mut Painter, letters: &Letters) -> Vec<u8> {
        let mut out = vec![0; 700 * 150 * 4];
        let mark = Mark {
            place: Affine::shift([2.0, 3.0]),
            colour: 0x1E6FD9,
            opacity: 1.0,
            form: Form::Letters(letters),
        };
        let target = Target {
            size: [700, 150],
            part: [0, 0, 700, 150],
            out: &mut out,
            row: 2800,
        };
        painter.draw_mark(&mark, [0.0; 2], target).unwrap();
        out
    }

    /// P13/AC-1, for every font of this computer: what a worker draws with the file of a font is what the user sees. The
    /// tests of the sandbox do it inside of it.
    #[test]
    fn every_font_draws_the_same_after_the_trip() {
        let fonts = Fonts::new().unwrap();
        let mut packer = Packer::default();
        let mut all = Vec::new();
        for (place, family) in fonts.families().into_iter().enumerate() {
            let text = Text {
                content: "Ñandú, ¿qué tal?\nΩж 漢字 العربية".to_owned(),
                font: family.name.clone(),
                size: 40,
                is_bold: place % 2 == 0,
                is_italic: place % 3 == 0,
                colour: 0,
                width: None,
                extent: [0.0; 2],
            };
            let letters = fonts.letters(&text).unwrap();
            // From the fonts of Windows or from ours, they are the same files.
            let windows = fonts.lay_out(&text).unwrap().letters().unwrap();
            packer.add(place as u32, &windows).unwrap();
            all.push((family.name, letters));
        }
        assert!(all.len() > 20);
        let (lettering, files) = packer.finish();
        let text = serde_json::to_string(&lettering).unwrap();
        let read: Lettering = serde_json::from_str(&text).unwrap();
        assert_eq!(read, lettering);
        let lent: Vec<_> = files
            .iter()
            .map(|file| {
                let handle = file.as_handle().try_clone_to_owned().unwrap();
                let handle = handle.into_raw_handle() as HandleValue;
                Lent::receive(handle, file.length()).unwrap()
            })
            .collect();
        let inside = OwnFonts::lent(&lent, &read.faces).unwrap();
        let mut painter = Painter::new().unwrap();
        for ((name, letters), (_, runs)) in all.iter().zip(read.texts) {
            let received = inside.letters(runs).unwrap();
            let (one, other) = (drawn(&mut painter, letters), drawn(&mut painter, &received));
            assert!(one == other, "{name}");
            assert!(one.iter().any(|byte| *byte > 0), "{name}");
        }
    }

    #[test]
    fn letters_that_are_not_whole_are_refused() {
        let fonts = OwnFonts::lent(&[], &[]).unwrap();
        let run = Run {
            face: 0,
            size: 10.0,
            at: [0.0; 2],
            level: 0,
            is_sideways: false,
            ids: vec![1],
            advances: vec![1.0],
            offsets: vec![[0.0; 2]],
        };
        assert!(fonts.letters(vec![run]).is_err());
        assert!(fonts.letters(Vec::new()).is_ok());
        let key = FaceKey {
            file: 0,
            index: 0,
            simulations: 0,
            axes: Vec::new(),
        };
        assert!(OwnFonts::lent(&[], &[key]).is_err());
    }
}
