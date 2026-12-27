//! Saving edited images with real workers: Direct2D draws in their sandbox (decision 0006). In new temporary folders and
//! from copies of the files of `cargo xtask fixtures`. It opens no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::saving::{Order, Saved, Saver, Target, follow};
use common::workers::{Picture, Whole};
use common::{Confined, STAGE, fixture, mark, names, wait, worker};
use leview_core::edit::{
    Adjust, Affine, Crop, EditDoc, Figure, Handle, Kind, Object, Proportion, Shape, Stroke, Text,
};
use leview_core::formats::FormatId;
use leview_core::picture::{PIXEL_BYTES, Size, byte_length};
use leview_core::save::{BEST_QUALITY, ExportOptions, OUTPUTS, extension};
use leview_image::compose::{Over, Source, compose};
use leview_win::drawing::Painter;
use leview_win::fonts::Fonts;
use leview_win::recycle::TrialFolder;
use leview_win::save_file::{Place, identify};

/// A copy of a sample in a folder of its own, open to be edited.
struct Session {
    folder: TrialFolder,
    path: PathBuf,
    mark: String,
    worker: Confined,
    picture: Arc<Picture>,
    /// The pixels as the editor has them.
    source: Source<'static>,
}

impl Session {
    fn of(name: &str) -> Self {
        let folder = TrialFolder::new("editing").unwrap();
        let path = folder.path().join(name);
        fs::copy(fixture(name), &path).unwrap();
        let worker = worker();
        wait(worker.open(path.clone(), STAGE)).unwrap();
        let (picture, view) = wait(worker.picture(None)).unwrap().keep().unwrap();
        Self {
            folder,
            mark: mark(&path),
            path,
            worker,
            source: Source::new(view, picture.size, picture.has_alpha).unwrap(),
            picture: Arc::new(picture),
        }
    }

    /// What the user sees at 100 %, all of it.
    fn preview(&self, edit: &EditDoc) -> (Vec<u8>, Size) {
        let size = edit.size(self.picture.size);
        let mut canvas = vec![0; byte_length(size)];
        let fonts = Fonts::new().unwrap();
        let letters = |_: &Object, text: &Text| Ok(Arc::new(fonts.letters(text)?));
        compose(
            &self.source,
            edit,
            &Over::new(&edit.objects, letters).unwrap(),
            &mut Painter::new().unwrap(),
            &mut canvas,
            &|_| {},
        )
        .unwrap();
        (canvas, size)
    }

    fn order(&self, edit: &EditDoc, format: FormatId, size: Size) -> Order {
        Order {
            picture: self.picture.clone(),
            edit: edit.clone(),
            options: ExportOptions {
                format,
                quality: BEST_QUALITY,
                width: size[0],
                height: size[1],
            },
            metadata: wait(self.worker.export_metadata(size)).unwrap(),
        }
    }

    fn save(&self, order: Order, target: &Target) {
        let (_follower, _, followed) = follow();
        let saved = self.worker.exporter().save(order, target.clone(), followed);
        assert_eq!(wait(saved).unwrap(), Saved::Done { leftover: None });
    }

    /// Saves a copy in a format and gives its pixels.
    fn copy(&self, edit: &EditDoc, format: FormatId, size: Size) -> Whole {
        let target = Target {
            path: self
                .folder
                .path()
                .join(format!("copy.{}", extension(format, ""))),
            place: Place::Free,
            original: identify(&self.path).unwrap(),
        };
        self.save(self.order(edit, format, size), &target);
        assert_eq!(mark(&self.path), self.mark, "the original has changed");
        // Another worker, because this one goes on with the original.
        let reader = worker();
        wait(reader.open(target.path.clone(), STAGE)).unwrap();
        let whole = wait(reader.whole()).unwrap();
        fs::remove_file(target.path).unwrap();
        whole
    }
}

/// Cropped, turned, flipped, straightened and adjusted.
fn everything(picture: Size) -> EditDoc {
    let mut edit = EditDoc::default();
    let geometry = &mut edit.geometry;
    let whole = geometry.kept(picture);
    let ratio = Proportion::ThreeTwo.ratio(picture);
    let by = [-f64::from(picture[0]) / 5.0, 0.0];
    let frame = geometry.pulled(picture, whole, Handle::LAST, by, ratio);
    geometry.set_crop(Some(frame));
    geometry.turn(1);
    geometry.flip_across();
    geometry.set_tilt(-35);
    edit.adjust = Adjust {
        brightness: 10,
        contrast: 20,
        saturation: -30,
    };
    edit
}

fn furthest(one: &[u8], other: &[u8]) -> u8 {
    assert_eq!(one.len(), other.len());
    let far = one.iter().zip(other).map(|(a, b)| a.abs_diff(*b));
    far.max().unwrap()
}

/// P12/AC-2 and FR-18/AC-1.
#[test]
fn the_file_is_what_the_user_saw() {
    for name in ["chart.png", "photo-12mp.jpg", "transparent.png"] {
        let session = Session::of(name);
        let edit = everything(session.picture.size);
        let (seen, size) = session.preview(&edit);
        let saved = session.copy(&edit, FormatId::Png, size);
        assert_eq!(saved.size, size, "{name}");
        // What cannot be seen has no colour.
        let pixels = seen
            .chunks(PIXEL_BYTES)
            .zip(saved.bytes.chunks(PIXEL_BYTES));
        for (seen, saved) in pixels.filter(|(seen, _)| seen[3] > 0) {
            assert!(furthest(seen, saved) <= 2, "{name}: {seen:?} {saved:?}");
        }
        assert_eq!(names(session.folder.path()), [name]);
    }
}

/// Texts in some of the fonts of this computer, a long stroke and two shapes, upright in the edited picture.
fn put_objects(edit: &mut EditDoc, picture: Size) {
    let families = Fonts::new().unwrap().families();
    let step = families.len().div_ceil(8);
    let texts = families.into_iter().step_by(step).map(|family| {
        Kind::Text(Text {
            content: "Ñandú, ¿qué tal? 🙂\nprimera mañana, Ωж 漢字 العربية".to_owned(),
            font: family.name,
            size: picture[0] / 40,
            is_bold: true,
            is_italic: false,
            colour: 0xFFFFFF,
            width: None,
            extent: [f64::from(picture[0]) / 2.0, f64::from(picture[0]) / 16.0],
        })
    });
    // As a message, it would be too long.
    let side = picture[0] as f32;
    let points = (0..60_000_u16).map(|at| {
        let turn = f32::from(at) / 700.0;
        let far = side * f32::from(at) / 60_000.0 / 3.0;
        [far * turn.cos(), far * turn.sin()]
    });
    let stroke = Kind::Stroke(Stroke {
        points: points.collect::<Vec<_>>().into(),
        colour: 0xFFD60A,
        opacity: 90,
        thickness: 9,
    });
    let shape = |figure, is_solid| {
        Kind::Shape(Shape {
            figure,
            ends: [[0.0, 0.0], [f64::from(side) / 4.0, f64::from(side) / 6.0]],
            is_solid,
            colour: 0xE5383B,
            opacity: 60,
            thickness: 8,
        })
    };
    let shapes = [
        shape(Figure::Arrow, false),
        shape(Figure::Ellipse, true),
        stroke,
    ];
    let back = edit.geometry.result(picture).affine.inverse();
    let kinds = texts.chain(shapes).zip(1..);
    edit.objects = kinds
        .map(|(kind, id)| {
            let across = f64::from(side) * 0.3;
            let down = f64::from(side) * (0.08 + 0.05 * f64::from(id));
            Object {
                id,
                placement: Affine::shift([across, down]).then(&back),
                kind,
            }
        })
        .collect();
}

/// P13/AC-1: the letters are those of the preview although there are no fonts in the sandbox, and what is said of an edit can
/// be longer than a message.
#[test]
fn the_file_has_what_was_put_over_the_picture() {
    let session = Session::of("chart.png");
    for is_turned in [false, true] {
        let mut edit = if is_turned {
            everything(session.picture.size)
        } else {
            EditDoc::default()
        };
        let (plain, _) = session.preview(&edit);
        put_objects(&mut edit, session.picture.size);
        let (seen, size) = session.preview(&edit);
        let saved = session.copy(&edit, FormatId::Png, size);
        let changed = plain.iter().zip(&seen).filter(|(a, b)| a != b).count();
        assert!(changed > seen.len() / 50, "{changed}");
        // With an angle, the picture under them may be one level away.
        let most = if is_turned { 2 } else { 0 };
        assert!(furthest(&seen, &saved.bytes) <= most);
    }
}

/// FR-12/AC-3: the marks of the corners go where the button says.
#[test]
fn a_turn_and_a_flip_can_be_read_in_the_file() {
    let session = Session::of("chart.png");
    let [red, green, blue, white] = [
        [40, 40, 220, 255],
        [70, 170, 40, 255],
        [210, 80, 50, 255],
        [245, 245, 245, 255],
    ];
    let corners = |whole: &Whole| {
        let [width, height] = whole.size;
        [
            (50, 50),
            (width - 50, 50),
            (50, height - 50),
            (width - 50, height - 50),
        ]
        .map(|(x, y)| whole.bytes[(y * width + x) as usize * 4..][..4].to_vec())
    };
    let mut turned = EditDoc::default();
    turned.geometry.turn(1);
    let saved = session.copy(&turned, FormatId::Png, [900, 1200]);
    assert_eq!(corners(&saved), [blue, red, white, green]);
    turned.geometry.flip_across();
    let saved = session.copy(&turned, FormatId::Png, [900, 1200]);
    assert_eq!(corners(&saved), [red, blue, green, white]);
}

/// FR-11/AC-5: HEIC and RAW are edited as the others, and saved in another format. Also with another size.
#[test]
fn what_leview_cannot_write_is_edited_and_saved_as_a_copy() {
    let samples: [(&str, &[FormatId]); 3] = [
        ("sample.heic", &OUTPUTS),
        ("adobe.dng", &[FormatId::Jpeg]),
        ("sample.svg", &[FormatId::Png]),
    ];
    for (name, formats) in samples {
        let session = Session::of(name);
        let edit = everything(session.picture.size);
        let size = edit.size(session.picture.size);
        for &format in formats {
            let saved = session.copy(&edit, format, size);
            assert_eq!(saved.size, size, "{name} {format:?}");
        }
        let half = size.map(|side| side / 2);
        assert_eq!(session.copy(&edit, FormatId::Jpeg, half).size, half);
    }
}

/// FR-18/AC-3 with edits.
#[test]
fn an_edited_photo_takes_the_place_of_its_original() {
    let session = Session::of("rotated-exif.jpg");
    assert_eq!(session.picture.size, [640, 400]);
    let mut edit = EditDoc::default();
    edit.geometry.set_crop(Some(Crop {
        centre: [200.0, 150.0],
        size: [300, 200],
    }));
    let (seen, size) = session.preview(&edit);
    let target = Target {
        path: session.path.clone(),
        place: Place::Over(identify(&session.path).unwrap().unwrap()),
        original: None,
    };
    session.save(session.order(&edit, FormatId::Jpeg, size), &target);
    assert_eq!(names(session.folder.path()), ["rotated-exif.jpg"]);
    let opened = wait(session.worker.open(session.path.clone(), STAGE)).unwrap();
    assert_eq!([opened.info.width, opened.info.height], [300, 200]);
    let saved = wait(session.worker.whole()).unwrap();
    let far = seen.iter().zip(&saved.bytes);
    let far: u64 = far.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    assert!((far as f64 / seen.len() as f64) < 2.0, "it is not upright");
}

/// The size that the dialog says is that of the edited picture.
#[test]
fn an_edited_picture_is_as_large_as_it_was_said() {
    let session = Session::of("chart.png");
    let edit = everything(session.picture.size);
    let order = session.order(&edit, FormatId::Webp, edit.size(session.picture.size));
    let estimated = wait(session.worker.exporter().estimate(order.clone())).unwrap();
    let target = Target {
        path: session.folder.path().join("copy.webp"),
        place: Place::Free,
        original: identify(&session.path).unwrap(),
    };
    session.save(order, &target);
    assert_eq!(target.path.metadata().unwrap().len(), estimated);
}
