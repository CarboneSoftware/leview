//! Saving an image from its window (FR-18), with the real workers and real files.
//!
//! Every test works on copies in a new temporary folder of its own, and looks at the end at what is left in it.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use common::expected;
use leview_e2e::Leview;
use leview_win::recycle::TrialFolder;
use uiautomation::patterns::UIValuePattern;

/// Others can read the file, and they can neither write nor delete it.
const FILE_SHARE_READ: u32 = 1;

/// A copy of a sample, alone in its folder.
struct Original {
    folder: TrialFolder,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Original {
    fn of(sample: &str, name: &str) -> Self {
        let folder = TrialFolder::new("e2e-save").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
        let path = folder.path().join(name);
        fs::copy(samples.join(sample), &path).unwrap();
        Self {
            bytes: fs::read(&path).unwrap(),
            folder,
            path,
        }
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn is_intact(&self) -> bool {
        fs::read(&self.path).unwrap() == self.bytes
    }

    /// Opens it, and then the dialog with Ctrl+S.
    fn open(&self) -> Leview {
        let leview = Leview::start(&[&self.path]).unwrap();
        leview.find("image").unwrap();
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        leview
    }
}

fn write(leview: &Leview, id: &str, text: &str) {
    let field = leview.find(id).unwrap();
    let value = field.get_pattern::<UIValuePattern>().unwrap();
    value.set_value(text).unwrap();
}

fn value(leview: &Leview, id: &str) -> String {
    let field = leview.find(id).unwrap();
    let value = field.get_pattern::<UIValuePattern>().unwrap();
    value.get_value().unwrap()
}

/// The other controls follow a change a moment after it.
#[track_caller]
fn wait_for_value(leview: &Leview, id: &str, text: &str) {
    let has_it = leview.wait_for(&format!("{id} with the value {text}"), || {
        (value(leview, id) == text).then_some(())
    });
    has_it.unwrap();
}

#[track_caller]
fn wait_for_name(leview: &Leview, id: &str, name: &str) {
    let named = leview.wait_for(&format!("{id} with the name {name}"), || {
        let said = leview.find(id).ok()?.get_name().ok()?;
        (said == name).then_some(())
    });
    named.unwrap();
}

#[track_caller]
fn wait_for_title(leview: &Leview, title: &str) {
    let has_it = leview.wait_for(&format!("the title {title}"), || {
        (leview.titles().ok()? == [title]).then_some(())
    });
    has_it.unwrap();
}

fn is_enabled(leview: &Leview, id: &str) -> bool {
    leview.find(id).unwrap().is_enabled().unwrap()
}

/// FR-18/AC-1, AC-5 and AC-6.
#[test]
fn a_smaller_copy_is_saved_and_shown() {
    let original = Original::of("info/preview.jpg", "IMG_2043.jpg");
    let leview = original.open();
    let copy = expected("IMG_2043 (copia)", "IMG_2043 (copy)");
    assert_eq!(value(&leview, "save-name"), copy);
    write(&leview, "save-width", "320");
    wait_for_value(&leview, "save-height", "200");
    wait_for_value(&leview, "save-name", "IMG_2043 (320)");
    let about = expected("Unos ", "About ");
    let estimated = leview.wait_for("the size of the file", || {
        let said = leview.find("save-size").ok()?.get_name().ok()?;
        said.starts_with(about).then_some(())
    });
    estimated.unwrap();
    leview.click("dialog-accept").unwrap();
    wait_for_title(&leview, "IMG_2043 (320).jpg - Leview");
    let saved = expected("Copia guardada", "Copy saved");
    wait_for_name(&leview, "file-notice", saved);
    leview.find("file-notice-show").unwrap();
    assert!(original.is_intact());
    assert_eq!(original.names(), ["IMG_2043 (320).jpg", "IMG_2043.jpg"]);
}

/// FR-18/AC-2.
#[test]
fn a_name_that_exists_is_asked_about() {
    let original = Original::of("image/sample.jpg", "a.jpg");
    let other = original.folder.path().join("b.jpg");
    fs::write(&other, "of another program").unwrap();
    let leview = original.open();
    write(&leview, "save-name", "b");
    leview.press("{enter}").unwrap();
    let title = expected("Ese nombre ya está en uso", "That name is already in use");
    wait_for_name(&leview, "dialog", title);
    leview.click("dialog-cancel").unwrap();
    leview.find("save-name").unwrap();
    assert_eq!(fs::read(&other).unwrap(), b"of another program");
    leview.click("dialog-accept").unwrap();
    wait_for_name(&leview, "dialog", title);
    leview.click("dialog-accept").unwrap();
    wait_for_title(&leview, "b.jpg - Leview");
    assert!(fs::read(&other).unwrap().starts_with(b"\xFF\xD8\xFF"));
    assert!(original.is_intact());
    assert_eq!(original.names(), ["a.jpg", "b.jpg"]);
}

/// FR-18/AC-3.
#[test]
fn the_original_is_replaced_after_confirming() {
    let original = Original::of("image/sample.png", "a.png");
    let leview = original.open();
    write(&leview, "save-width", "64");
    leview.click("save-replace").unwrap();
    let title = expected("¿Reemplazar a.png?", "Replace a.png?");
    wait_for_name(&leview, "dialog", title);
    leview.press("{esc}").unwrap();
    leview.find("save-name").unwrap();
    assert!(original.is_intact());
    leview.click("save-replace").unwrap();
    wait_for_name(&leview, "dialog", title);
    leview.click("dialog-accept").unwrap();
    let said = expected("Se reemplazó a.png", "a.png was replaced");
    wait_for_name(&leview, "file-notice", said);
    let now = fs::read(&original.path).unwrap();
    // Its width, which every PNG has in the same place.
    assert_eq!(now[16..20], 64_u32.to_be_bytes());
    assert_eq!(original.names(), ["a.png"]);
}

/// FR-18/AC-4 and P11/AC-3.
#[test]
fn an_original_that_would_lose_something_is_not_replaced() {
    for sample in [
        "image/sample.heic",
        "image/adobe.dng",
        "image/sample.svg",
        "info/pages.tif",
        "info/layers.tif",
        "image/animated.webp",
    ] {
        let name = Path::new(sample).file_name().unwrap().to_str().unwrap();
        let original = Original::of(sample, name);
        let leview = original.open();
        leview.find("save-no-replace").unwrap();
        assert!(!is_enabled(&leview, "save-replace"), "{sample}");
        if name == "animated.webp" {
            leview.find("save-one-frame").unwrap();
        }
        leview.press("{esc}").unwrap();
        leview.find("image").unwrap();
        assert!(original.is_intact());
        assert_eq!(original.names(), [name]);
    }
}

/// What the user decided for a photo with a video, HDR data or a depth map: it is said, and said again before replacing.
#[test]
fn what_a_phone_left_in_a_photo_is_said_before_it_is_lost() {
    for (sample, notice, spanish, english) in [
        (
            "info/motion.jpg",
            "save-without-video",
            "Su video corto también se perderá.",
            "Its short video will be lost too.",
        ),
        (
            "info/gain-map.jpg",
            "save-without-hdr",
            "Sus datos HDR, que la hacen brillar más en algunas pantallas, también se perderán.",
            "Its HDR data, which makes it brighter on some screens, will be lost too.",
        ),
        (
            "info/depth.jpg",
            "save-without-depth",
            "Su mapa de profundidad, que algunos programas usan para desenfocar el fondo, también se perderá.",
            "Its depth map, which some programs use to blur the background, will be lost too.",
        ),
    ] {
        let original = Original::of(sample, "a.jpg");
        let leview = original.open();
        leview.find(notice).unwrap();
        leview.click("save-replace").unwrap();
        let title = expected("¿Reemplazar a.jpg?", "Replace a.jpg?");
        wait_for_name(&leview, "dialog", title);
        let again = expected(spanish, english);
        let is_said = leview.wait_for("what is lost", || {
            let parts = leview.parts_of("dialog").ok()?;
            let mut names = parts.iter().filter_map(|part| part.get_name().ok());
            names.any(|name| name.contains(again)).then_some(())
        });
        is_said.unwrap();
        leview.click("dialog-accept").unwrap();
        leview.find("file-notice").unwrap();
        assert!(!original.is_intact());
        assert_eq!(original.names(), ["a.jpg"]);
    }

    // A normal photo with a smaller copy says nothing.
    let original = Original::of("info/second-preview.jpg", "a.jpg");
    let leview = original.open();
    leview.find("save-replace").unwrap();
    let parts = leview.parts_of("dialog").unwrap();
    let is_said = parts.iter().any(|part| {
        let id = part.get_automation_id().unwrap_or_default();
        id.starts_with("save-without")
    });
    assert!(!is_said);
}

/// FR-18/AC-8.
#[test]
fn a_file_in_use_is_not_replaced_and_says_why() {
    let original = Original::of("image/sample.jpg", "a.jpg");
    let leview = original.open();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&original.path)
        .unwrap();
    leview.click("save-replace").unwrap();
    wait_for_name(
        &leview,
        "dialog",
        expected("¿Reemplazar a.jpg?", "Replace a.jpg?"),
    );
    leview.press("{enter}").unwrap();
    let title = expected("La imagen no se guardó", "The image wasn’t saved");
    wait_for_name(&leview, "dialog", title);
    assert_eq!(original.names(), ["a.jpg"]);
    assert!(original.is_intact());
    drop(lock);
    // What was chosen is still there.
    leview.click("dialog-accept").unwrap();
    leview.find("save-name").unwrap();
}

/// P11/AC-2, P11/AC-5 and BR-08.
#[test]
fn closing_during_a_save_asks_and_leaves_nothing() {
    let original = Original::of("image/photo-12mp.jpg", "a.jpg");
    let mut leview = original.open();
    // It takes some seconds.
    leview.click("save-png").unwrap();
    write(&leview, "save-width", "16000");
    leview.click("dialog-accept").unwrap();
    leview.find("save-progress").unwrap();
    leview.close().unwrap();
    let title = expected("Todavía se está guardando", "Still saving");
    wait_for_name(&leview, "dialog", title);
    leview.click("dialog-accept").unwrap();
    leview.find("save-progress").unwrap();

    // With the button of the window too.
    leview.click("window-close").unwrap();
    wait_for_name(&leview, "dialog", title);
    leview.click("save-leave").unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert!(original.is_intact());
    assert_eq!(original.names(), ["a.jpg"]);
}

/// P11/AC-2.
#[test]
fn a_cancelled_save_goes_back_to_the_dialog() {
    let original = Original::of("image/photo-12mp.jpg", "a.jpg");
    let leview = original.open();
    leview.click("save-png").unwrap();
    write(&leview, "save-width", "16000");
    leview.click("dialog-accept").unwrap();
    leview.find("save-progress").unwrap();
    leview.click("dialog-cancel").unwrap();
    let again = leview.wait_for("the dialog as it was", || {
        is_enabled(&leview, "dialog-accept").then_some(())
    });
    again.unwrap();
    assert_eq!(value(&leview, "save-width"), "16000");
    assert!(original.is_intact());
    assert_eq!(original.names(), ["a.jpg"]);
}

/// FR-18/AC-7.
#[test]
fn a_transparent_image_becomes_white_after_saying_so() {
    let original = Original::of("image/transparent.png", "a.png");
    let leview = original.open();
    for id in ["save-bmp", "save-jpeg"] {
        leview.click(id).unwrap();
        leview.find("save-white").unwrap();
    }
    leview.click("save-bmp").unwrap();
    write(&leview, "save-name", "b");
    leview.click("dialog-accept").unwrap();
    wait_for_title(&leview, "b.bmp - Leview");
    let saved = fs::read(original.folder.path().join("b.bmp")).unwrap();
    // The last row comes first, and its corner is transparent in the sample.
    let pixels = u32::from_le_bytes(saved[10..14].try_into().unwrap());
    let corner = usize::try_from(pixels).unwrap();
    assert_eq!(saved[corner..corner + 3], [255; 3]);
    assert!(original.is_intact());
}

/// The original is not the file that was opened any more.
#[test]
fn a_change_of_another_program_is_said_before_it_is_lost() {
    let original = Original::of("image/sample.jpg", "a.jpg");
    let leview = original.open();
    fs::write(&original.path, "of another program").unwrap();
    leview.click("save-replace").unwrap();
    let title = expected("¿Reemplazar a.jpg?", "Replace a.jpg?");
    wait_for_name(&leview, "dialog", title);
    let said = expected(
        "cambió después de abrirlo",
        "has changed since you opened it",
    );
    let parts = leview.parts_of("dialog").unwrap();
    let mut names = parts.iter().filter_map(|part| part.get_name().ok());
    assert!(names.any(|name| name.contains(said)));
    leview.press("{esc}").unwrap();
    leview.find("save-name").unwrap();
    assert_eq!(fs::read(&original.path).unwrap(), b"of another program");
    assert_eq!(original.names(), ["a.jpg"]);
}

/// In the smallest window the options do not fit, and the control with the keyboard has to be in sight.
#[test]
fn the_keyboard_is_always_in_sight_in_a_small_window() {
    let original = Original::of("image/sample.jpg", "a.jpg");
    let leview = Leview::start(&[&original.path]).unwrap();
    leview.find("image").unwrap();
    leview.resize(480.0, 400.0).unwrap();
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    let mut hidden = Vec::new();
    for id in ["save-quality", "save-width", "save-lock", "save-height"] {
        let mut focused = String::new();
        for _ in 0..12 {
            focused = leview.focused().unwrap().get_automation_id().unwrap();
            if focused == id {
                break;
            }
            leview.press("{tab}").unwrap();
        }
        assert_eq!(focused, id);
        // The buttons stay under what can be scrolled.
        let is_seen = || {
            let control = leview.find(id).ok()?.get_bounding_rectangle().ok()?;
            let buttons = leview.find("dialog-cancel").ok()?;
            let buttons = buttons.get_bounding_rectangle().ok()?;
            (control.get_bottom() <= buttons.get_top()).then_some(())
        };
        if leview.wait_for("the control in sight", is_seen).is_err() {
            hidden.push(id);
        }
    }
    assert!(hidden.is_empty(), "out of sight: {hidden:?}");
}
