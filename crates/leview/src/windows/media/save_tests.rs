//! Saving the image of a window, without writing any file.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    Bounds, Modifiers, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point,
    px, size,
};
use leview_core::formats::FormatId;
use leview_core::ipc::{Attached, ExportMetadata, ImageInfo, Unseen};
use leview_win::file::FileId;
use serde_json::Value;

use super::*;
use crate::editor::save_dialog::testing::{FakeSaver, use_fake_saver};
use crate::file_actions::testing::FakeFiles;
use crate::i18n::Language;
use crate::opening::testing::{Fakes, use_fake_files};
use crate::saving::Saved;
use crate::ui::testing::{
    accessibility_tree, announced, assert_announced, assert_read_with_the_keyboard, can_press,
    focused, press,
};
use crate::viewer::image::testing::{Shared, give_pictures, pixels};
use crate::windows::MIN_SIZE;
use crate::workers::Frame;

struct Window<'a> {
    images: Shared,
    saver: Arc<Mutex<FakeSaver>>,
    actions: Arc<Mutex<FakeFiles>>,
    cx: &'a mut VisualTestContext,
}

const JPEG: ImageInfo = ImageInfo {
    format: FormatId::Jpeg,
    width: 0,
    height: 0,
    bit_depth: 8,
    pixel_bits: 24,
    has_alpha: false,
    pages: 1,
    animated: false,
    unseen: Vec::new(),
    attached: Vec::new(),
    density: None,
    rendered: [0, 0],
};

/// Opens the first of these files, whose contents are those of `info`.
fn open_in<'a>(
    language: Language,
    names: &[&'static str],
    info: ImageInfo,
    cx: &'a mut TestAppContext,
) -> Window<'a> {
    let (fakes, saver) = cx.update(|cx| {
        app::init(language, cx);
        (use_fake_files(cx), use_fake_saver(cx))
    });
    let Fakes {
        images,
        folder,
        actions,
        ..
    } = fakes;
    folder.lock().unwrap().names = names.to_vec();
    images.lock().unwrap().info = Some(info);
    let path = PathBuf::from(r"C:\Fotos").join(names[0]);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        media.show(path.into(), window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(1000.0), px(900.0)));
    cx.run_until_parked();
    Window {
        images,
        saver,
        actions,
        cx,
    }
}

fn open<'a>(name: &'static str, info: ImageInfo, cx: &'a mut TestAppContext) -> Window<'a> {
    open_in(Language::English, &[name], info, cx)
}

impl Window<'_> {
    fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, id: &'static str) {
        self.cx.run_until_parked();
        let centre = self.cx.debug_bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    /// Writes in a field in the place of what it has.
    fn write(&mut self, id: &'static str, text: &str) {
        self.click(id);
        self.press("ctrl-a");
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// What a screen reader knows of a field.
    fn field(&mut self, id: &str) -> Value {
        let tree = accessibility_tree(self.cx);
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let id = format!("Name(\"{id}\")");
        let field = nodes.find(|node| node["element_id"] == id).unwrap();
        field["aria"].clone()
    }

    /// What a field has.
    fn value(&mut self, id: &str) -> String {
        self.field(id)["value"].as_str().unwrap().to_owned()
    }

    /// Whether a screen reader can go to a field and write in it.
    fn can_be_changed(&mut self, id: &str) -> bool {
        let field = self.field(id);
        let actions = field["on_action"].as_array();
        let can = |name: &str| actions.is_some_and(|all| all.iter().any(|action| action == name));
        assert_eq!(can("Focus"), can("SetValue"));
        can("SetValue")
    }

    fn title(&mut self) -> String {
        self.cx.run_until_parked();
        self.cx.window_title().unwrap_or_default()
    }

    fn notices(&mut self) -> Vec<String> {
        let mut said = announced(self.cx);
        said.retain(|(role, _)| role == "Status" || role == "Alert");
        said.into_iter().map(|(_, said)| said).collect()
    }

    fn says(&mut self, text: &str) -> bool {
        self.notices().iter().any(|said| said == text)
    }

    /// What was saved since the last time.
    fn saved(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        std::mem::take(&mut self.saver.lock().unwrap().saved)
    }

    /// The user stops for a while.
    fn rest(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.cx.run_until_parked();
    }
}

/// A file with another number each time.
fn another(number: u64) -> FileId {
    FileId::with_number(number)
}

/// FR-18/AC-1.
#[gpui::test]
fn an_image_is_saved_as_a_copy_and_shown(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    assert_announced(window.cx, "Dialog", "Save image");
    assert_eq!(focused(window.cx), "Name");
    assert_eq!(window.value("save-name"), "40x30 (copy)");
    assert_eq!(window.value("save-folder"), r"C:\Fotos");
    window.press("enter");
    assert_eq!(window.saved(), ["40x30 (copy).jpg jpeg 90 40x30 free"]);
    assert_eq!(window.title(), "40x30 (copy).jpg - Leview");
    assert!(!window.sees("dialog"));
}

#[gpui::test]
fn what_was_saved_can_be_shown_in_its_folder(cx: &mut TestAppContext) {
    // The copy is an image that the test can open.
    let mut window = open(
        "40x30.png",
        ImageInfo {
            format: FormatId::Png,
            ..JPEG
        },
        cx,
    );
    window.click("save-as");
    window.write("save-name", "80x60");
    window.click("dialog-accept");
    assert_eq!(window.title(), "80x60.png - Leview");
    assert_eq!(window.notices(), ["Copy saved"]);
    window.click("file-notice-show");
    assert_eq!(window.actions.lock().unwrap().take(), ["show 80x60.png"]);
    assert_eq!(
        window.images.lock().unwrap().metadata.last(),
        Some(&[40, 30])
    );
}

/// FR-18/AC-2.
#[gpui::test]
fn a_name_that_exists_is_asked_about(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.saver.lock().unwrap().there = vec![("lago.jpg", another(7))];
    window.press("ctrl-s");
    window.write("save-name", "lago");
    window.press("enter");
    assert_announced(window.cx, "Dialog", "That name is already in use");
    let text =
        "There is already a file called lago.jpg in this folder. Do you want to overwrite it?";
    assert_announced(window.cx, "Label", text);
    assert_eq!(window.saved(), [""; 0]);
    window.click("dialog-cancel");
    assert_eq!(focused(window.cx), "Name");
    assert_eq!(window.value("save-name"), "lago");
    window.press("enter enter");
    assert_eq!(window.saved(), ["lago.jpg jpeg 90 40x30 over"]);

    // One that appears while it is being saved.
    let mut window = open("40x30.png", JPEG, cx);
    window.saver.lock().unwrap().ending = Some(Ok(Saved::Taken(another(8))));
    window.press("ctrl-s enter");
    assert_announced(window.cx, "Dialog", "That name is already in use");
    window.press("enter");
    assert_eq!(
        window.saved(),
        [
            "40x30 (copy).jpg jpeg 90 40x30 free",
            "40x30 (copy).jpg jpeg 90 40x30 over"
        ]
    );
}

/// FR-18/AC-3 and BR-01.
#[gpui::test]
fn the_original_is_replaced_only_after_asking(cx: &mut TestAppContext) {
    let mut window = open(
        "40x30.png",
        ImageInfo {
            format: FormatId::Png,
            ..JPEG
        },
        cx,
    );
    window.saver.lock().unwrap().there = vec![("40x30.png", FileId::default())];
    // Its own name is not a way around the question.
    window.press("ctrl-s");
    window.write("save-name", "40x30");
    window.press("enter");
    assert!(window.says("This is the name of the original. Choose another one."));
    assert!(!can_press(window.cx, "Save as copy"));
    assert_eq!(window.saved(), [""; 0]);

    window.click("save-replace");
    assert_announced(window.cx, "Dialog", "Replace 40x30.png?");
    let text = "The original will be overwritten. You can’t undo this.";
    assert_announced(window.cx, "Label", text);
    window.press("escape");
    assert_announced(window.cx, "Dialog", "Save image");
    assert_eq!(window.saved(), [""; 0]);
    window.click("save-replace");
    window.click("dialog-accept");
    assert_eq!(window.saved(), ["40x30.png png 90 40x30 replace"]);
    assert_eq!(window.title(), "40x30.png - Leview");
    assert_eq!(window.notices(), ["40x30.png was replaced"]);

    // Another program has written in it since it was opened.
    window.saver.lock().unwrap().there = vec![("40x30.png", another(9))];
    window.press("ctrl-s");
    window.click("save-replace");
    let text = "The original will be overwritten. You can’t undo this. The file has changed since you opened it, and those changes will be lost too.";
    assert_announced(window.cx, "Label", text);
    // And again before it is replaced.
    window.saver.lock().unwrap().ending = Some(Ok(Saved::Taken(another(10))));
    window.press("enter");
    assert_announced(window.cx, "Dialog", "Replace 40x30.png?");
    window.press("enter");
    assert_eq!(window.saved().len(), 2);
    assert!(!window.sees("dialog"));
}

/// FR-18/AC-4 and P11/AC-3.
#[gpui::test]
fn an_original_that_cannot_be_replaced_says_why(cx: &mut TestAppContext) {
    for (info, reason) in [
        (
            ImageInfo {
                format: FormatId::Heic,
                ..JPEG
            },
            "The original can’t be replaced because Leview opens HEIC files but can’t write them.",
        ),
        (
            ImageInfo {
                format: FormatId::Tiff,
                pages: 3,
                ..JPEG
            },
            "The original can’t be replaced because its other pages would be lost.",
        ),
        (
            ImageInfo {
                format: FormatId::Webp,
                animated: true,
                ..JPEG
            },
            "The original can’t be replaced because its animation would be lost.",
        ),
    ] {
        let mut window = open("40x30.png", info.clone(), cx);
        window.press("ctrl-s");
        assert!(window.says(reason), "{:?}", window.notices());
        assert!(!can_press(window.cx, "Replace original…"));
        assert_eq!(
            window.says("Only the frame shown will be saved, without the animation."),
            info.animated
        );
        assert_eq!(
            window.says("Only the page shown will be saved, without the others."),
            info.pages > 1
        );
        window.click("save-replace");
        assert_announced(window.cx, "Dialog", "Save image");
    }

    // One that keeps its name keeps its format too.
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    assert!(can_press(window.cx, "Replace original…"));
    window.click("save-png");
    assert!(!can_press(window.cx, "Replace original…"));
    assert!(window.says("To replace the original, choose JPEG, which is its format."));
}

/// FR-18/AC-5.
#[gpui::test]
fn a_side_follows_the_other_unless_it_is_unlocked(cx: &mut TestAppContext) {
    let mut window = open("4000x3000.png", JPEG, cx);
    window.press("ctrl-s");
    assert_eq!(window.value("save-name"), "4000x3000 (copy)");
    window.write("save-width", "1600");
    assert_eq!(window.value("save-height"), "1200");
    assert_eq!(window.value("save-name"), "4000x3000 (1600)");
    window.write("save-height", "600");
    assert_eq!(window.value("save-width"), "800");
    let stretched = "The picture will be stretched: width and height no longer match the original.";
    assert!(!window.says(stretched));

    window.click("save-lock");
    window.write("save-width", "1600");
    assert_eq!(window.value("save-height"), "600");
    assert!(window.says(stretched));
    window.write("save-name", "mine");
    window.press("enter");
    assert_eq!(window.saved(), ["mine.jpg jpeg 90 1600x600 free"]);

    // With it locked again, the proportion comes back. The name of the user stays.
    let mut window = open("4000x3000.png", JPEG, cx);
    window.press("ctrl-s");
    window.click("save-lock");
    window.write("save-width", "100");
    window.write("save-name", "mine");
    window.click("save-lock");
    assert_eq!(window.value("save-height"), "75");
    window.click("save-webp");
    assert_eq!(window.value("save-name"), "mine");
    window.click("save-width");
    window.press("ctrl-a delete");
    assert_eq!(window.value("save-height"), "");
    assert!(!can_press(window.cx, "Save as copy"));
    assert!(window.says(
        "Each side can have from 1 to 16,383 px, and the whole picture up to 268 megapixels."
    ));
    window.press("enter");
    assert_eq!(window.saved(), [""; 0]);
}

/// FR-18/AC-6.
#[gpui::test]
fn the_size_of_the_file_follows_the_quality(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    assert!(window.says("Calculating the size…"));
    window.rest();
    assert!(window.says("About 879 KB"), "{:?}", window.notices());
    // It is worked out once, when the user stops.
    while focused(window.cx) != "Quality" {
        window.press("tab");
    }
    window.press("left left left");
    assert!(window.says("Calculating the size…"));
    window.rest();
    assert!(window.says("About 850 KB"), "{:?}", window.notices());
    let asked: Vec<_> = {
        let saver = window.saver.lock().unwrap();
        saver
            .estimated
            .iter()
            .map(|options| options.quality)
            .collect()
    };
    assert_eq!(asked, [90, 87]);
    window.press("home");
    window.press("shift-tab");
    window.click("save-png");
    assert!(!window.sees("save-quality") && !window.sees("save-size"));
    window.click("save-webp");
    window.rest();
    assert!(window.says("About 10 KB"), "{:?}", window.notices());
    window.press("ctrl-s");
    window.click("dialog-accept");
    assert_eq!(window.saved(), ["40x30 (copy).webp webp 1 40x30 free"]);
}

/// FR-18/AC-7 and P11/AC-4.
#[gpui::test]
fn what_is_lost_is_said_before_saving(cx: &mut TestAppContext) {
    let info = ImageInfo {
        format: FormatId::Png,
        has_alpha: true,
        bit_depth: 16,
        ..JPEG
    };
    let mut window = open("40x30.png", info, cx);
    window.press("ctrl-s");
    let bits = "The original has 16 bits per channel. What is saved will have 8.";
    assert!(window.says(bits));
    assert!(!window.sees("save-white"));
    window.click("save-jpeg");
    assert!(window.says("JPEG has no transparency. Transparent areas will become white."));
    window.click("save-bmp");
    assert!(window.says("BMP has no transparency. Transparent areas will become white."));
    window.click("save-webp");
    assert!(!window.sees("save-white") && window.says(bits));
}

/// FR-18/AC-7 with an animation that starts without anything transparent.
#[gpui::test]
fn the_picture_that_is_saved_says_whether_it_is_transparent(cx: &mut TestAppContext) {
    let info = ImageInfo {
        format: FormatId::Gif,
        animated: true,
        ..JPEG
    };
    let mut window = open("40x30.png", info, cx);
    {
        let mut images = window.images.lock().unwrap();
        images.hold_pictures = true;
        images.picture_alpha = Some(true);
    }
    window.press("ctrl-s");
    // It is not known yet, so nothing is saved. If it takes long, it is said why.
    assert!(!can_press(window.cx, "Save as copy"));
    assert!(!window.sees("save-preparing"));
    window.rest();
    assert!(window.says("Preparing the image…"));
    window.press("enter");
    assert_eq!(window.saved(), [""; 0]);
    give_pictures(&window.images);
    assert!(!window.sees("save-preparing"));
    assert_eq!(window.value("save-name"), "40x30 (copy)");
    window.click("save-jpeg");
    assert!(window.says("JPEG has no transparency. Transparent areas will become white."));
    window.press("escape ctrl-s");
    // The format that loses nothing.
    window.write("save-name", "80x60");
    window.press("enter");
    assert_eq!(window.saved(), ["80x60.png png 90 40x30 free"]);
}

/// The user decided that these two are said and do not stop anything.
#[gpui::test]
fn what_a_phone_left_in_a_photo_is_said_and_said_again(cx: &mut TestAppContext) {
    let info = ImageInfo {
        attached: vec![Attached::Video, Attached::Hdr, Attached::Depth],
        ..JPEG
    };
    let mut window = open("40x30.png", info, cx);
    window.press("ctrl-s");
    for text in [
        "This photo has a short video. What is saved will have only the picture.",
        "This photo has HDR data, which makes it brighter on some screens. What is saved won’t have it.",
        "This photo has a depth map, which some programs use to blur the background. What is saved won’t have it.",
    ] {
        assert!(window.says(text), "{:?}", window.notices());
    }
    window.click("save-replace");
    let text = "The original will be overwritten. You can’t undo this. Its short video will be lost too. Its HDR data, which makes it brighter on some screens, will be lost too. Its depth map, which some programs use to blur the background, will be lost too.";
    assert_announced(window.cx, "Label", text);
    window.press("enter");
    assert_eq!(window.saved(), ["40x30.png jpeg 90 40x30 replace"]);
}

/// BR-02.
#[gpui::test]
fn what_is_not_seen_in_a_tiff_keeps_it_from_being_replaced(cx: &mut TestAppContext) {
    for (unseen, reason) in [
        (
            Unseen::Layers,
            "The original can’t be replaced because its layers would be lost.",
        ),
        (
            Unseen::Channels,
            "The original can’t be replaced because it has channels that aren’t shown, and they would be lost.",
        ),
        (
            Unseen::Pictures,
            "The original can’t be replaced because it has other pictures that aren’t shown, and they would be lost.",
        ),
    ] {
        let info = ImageInfo {
            format: FormatId::Tiff,
            unseen: vec![unseen],
            ..JPEG
        };
        let mut window = open("40x30.png", info, cx);
        window.press("ctrl-s");
        assert!(window.says(reason), "{:?}", window.notices());
        assert!(!can_press(window.cx, "Replace original…"));
    }
}

/// BR-04.
#[gpui::test]
fn metadata_that_will_not_be_saved_is_said(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.images.lock().unwrap().carried = ExportMetadata {
        exif: vec![1],
        ..ExportMetadata::default()
    };
    window.press("ctrl-s");
    assert!(!window.sees("save-no-metadata") && !window.sees("save-less-metadata"));
    window.click("save-bmp");
    let text = "BMP keeps no metadata, such as the date, the camera or the place.";
    assert!(window.says(text));
    window.press("escape");
    window.images.lock().unwrap().carried.is_partial = true;
    window.press("ctrl-s");
    let text = "Some metadata of the original won’t be saved.";
    assert!(window.says(text));
    // Nor is it known what there is.
    window.press("escape");
    window.images.lock().unwrap().no_metadata = true;
    window.press("ctrl-s");
    assert!(window.says(text));
}

/// Windows failed halfway, also if the user wanted to close the window.
#[gpui::test]
fn files_that_lost_their_names_are_told(cx: &mut TestAppContext) {
    let aside = |is_certain| Saved::Aside {
        old: r"C:\Fotos\.a.1.leview-tmp".into(),
        new: r"C:\Fotos\.a.2.leview-tmp".into(),
        is_certain,
    };
    let text = "Windows moved 40x30.png aside and couldn’t put it back. The file that was there is now called .a.1.leview-tmp, and the new image .a.2.leview-tmp. Both are in the same folder: rename the one you want to 40x30.png.";
    let unsure = "Windows failed while it was replacing 40x30.png, and Leview couldn’t check how the files were left. If the file that was there isn’t in its place, it is in the same folder as .a.1.leview-tmp. The new image is there as .a.2.leview-tmp.";
    for (is_leaving, is_certain) in [(false, true), (true, true), (true, false)] {
        let text = if is_certain { text } else { unsure };
        let mut window = open("40x30.png", JPEG, cx);
        window.saver.lock().unwrap().hold = true;
        window.press("ctrl-s");
        window.click("save-replace");
        window.press("enter");
        if is_leaving {
            assert!(!window.cx.simulate_close());
            window.click("save-leave");
        }
        window.saver.lock().unwrap().end(aside(is_certain));
        assert_announced(window.cx, "Dialog", "The image wasn’t saved");
        assert_announced(window.cx, "Label", text);
        let unchanged = (
            "Label".to_owned(),
            "The original hasn’t changed.".to_owned(),
        );
        assert!(!announced(window.cx).contains(&unchanged));
        window.press("enter");
        assert!(!window.sees("dialog"));
    }
}

#[gpui::test]
fn an_old_version_that_stays_is_told(cx: &mut TestAppContext) {
    let png = || ImageInfo {
        format: FormatId::Png,
        ..JPEG
    };
    let leftover = || {
        Some(Ok(Saved::Done {
            leftover: Some(r"C:\Fotos\.a.1.leview-tmp".into()),
            is_exposed: false,
        }))
    };
    let mut window = open("40x30.png", png(), cx);
    window.saver.lock().unwrap().ending = leftover();
    window.press("ctrl-s");
    window.click("save-replace");
    window.press("enter");
    assert_eq!(
        window.notices(),
        [
            "40x30.png was replaced. Its old version couldn’t be deleted and is still in the folder as .a.1.leview-tmp."
        ]
    );
    window.saver.lock().unwrap().ending = leftover();
    window.press("ctrl-s");
    window.write("save-name", "80x60");
    window.press("enter");
    assert_eq!(
        window.notices(),
        [
            "Copy saved. The file it replaced couldn’t be deleted and is still in the folder as .a.1.leview-tmp."
        ]
    );
}

/// BR-04: a user who has hidden something has to know that it may still be in the file.
#[gpui::test]
fn what_may_still_show_what_is_hidden_is_told(cx: &mut TestAppContext) {
    let png = ImageInfo {
        format: FormatId::Png,
        ..JPEG
    };
    let mut window = open("40x30.png", png, cx);
    let told = "40x30.png was saved, but it may still have a small copy of what you hid, which couldn’t be deleted. Before sharing it, save it with another name.";
    let old =
        "The file it replaced couldn’t be deleted and is still in the folder as .a.1.leview-tmp.";
    for (leftover, expected) in [
        (None, told.to_owned()),
        (
            Some(r"C:\Fotos\.a.1.leview-tmp".into()),
            format!("{told} {old}"),
        ),
    ] {
        window.saver.lock().unwrap().ending = Some(Ok(Saved::Done {
            leftover,
            is_exposed: true,
        }));
        window.press("ctrl-s");
        window.click("save-replace");
        window.press("enter");
        assert_eq!(window.notices(), [expected]);
    }
}

#[gpui::test]
fn a_name_or_a_folder_that_cannot_be_says_why(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    window.write("save-name", "Lake 7:30?");
    assert!(window.says("A file name can’t contain \\ / : * ? \" < > |"));
    assert!(!can_press(window.cx, "Save as copy"));
    window.press("enter");
    assert_eq!(window.saved(), [""; 0]);
    window.write("save-name", "Lake");
    assert!(can_press(window.cx, "Save as copy"));
    window.write("save-folder", "Photos");
    assert!(window.sees("save-folder-error"));
    assert!(!can_press(window.cx, "Save as copy"));

    window.click("save-change-folder");
    window.cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![PathBuf::from(r"D:\Copias")])
    });
    assert_eq!(window.value("save-folder"), r"D:\Copias");
    assert!(!window.sees("save-folder-error"));
    window.click("dialog-accept");
    assert_eq!(window.saved(), ["Lake.jpg jpeg 90 40x30 free"]);
}

/// FR-18/AC-8.
#[gpui::test]
fn a_save_that_fails_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    for (kind, text, accept) in [
        (
            ErrorKind::DiskFull,
            "Drive C: is full. Free some space or choose another folder.",
            "Choose another folder",
        ),
        (
            ErrorKind::NoPermission,
            "You don’t have permission to write in this folder. Choose another one.",
            "Choose another folder",
        ),
        (
            ErrorKind::InUse,
            "Another program is using mine.jpg. Close it there and try again.",
            "Try again",
        ),
        (
            ErrorKind::Internal,
            "Leview couldn’t write the file. Try again in a moment.",
            "Try again",
        ),
    ] {
        let mut window = open("40x30.png", JPEG, cx);
        window.saver.lock().unwrap().ending = Some(Err(kind));
        window.press("ctrl-s");
        window.write("save-name", "mine");
        window.press("enter");
        assert_announced(window.cx, "Dialog", "The image wasn’t saved");
        assert_announced(window.cx, "Label", text);
        assert_announced(window.cx, "Label", "The original hasn’t changed.");
        assert!(can_press(window.cx, accept) && can_press(window.cx, "Close"));
        assert_eq!(window.title(), "40x30.png - Leview");
        window.saved();
        window.press("enter");
        // What the user had chosen is still there.
        assert_eq!(window.value("save-name"), "mine");
        assert_eq!(
            window.cx.did_prompt_for_paths(),
            accept == "Choose another folder"
        );
        if window.cx.did_prompt_for_paths() {
            window.cx.simulate_path_prompt_response(|_| None);
        }
        window.click("dialog-accept");
        assert_eq!(window.saved(), ["mine.jpg jpeg 90 40x30 free"]);
    }

    // The pixels cannot be read again.
    let mut window = open("40x30.png", JPEG, cx);
    window.images.lock().unwrap().picture_failure = Some(ErrorKind::Damaged);
    window.press("ctrl-s enter");
    let text = "The image has changed since you opened it. Open it again to save it.";
    assert_announced(window.cx, "Label", text);
    window.press("escape");
    assert!(!window.sees("dialog"));
    assert_eq!(window.saved(), [""; 0]);
}

/// P11/AC-2.
#[gpui::test]
fn a_save_says_how_far_it_is_and_can_be_cancelled(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.saver.lock().unwrap().hold = true;
    window.press("ctrl-s enter");
    assert_announced(window.cx, "ProgressIndicator", "Saving…");
    window.saver.lock().unwrap().tell(62);
    window.cx.run_until_parked();
    let bar = window.cx.debug_bounds("save-progress").unwrap();
    assert!(bar.size.width > px(500.0));
    // Nothing can be changed, only cancelled.
    for field in ["save-name", "save-folder", "save-width", "save-height"] {
        assert!(!window.can_be_changed(field), "{field}");
    }
    assert!(!can_press(window.cx, "Save as copy") && !can_press(window.cx, "Replace original…"));
    window.click("save-png");
    window.click("save-name");
    window.cx.simulate_input("x");
    window.press("enter");
    assert_eq!(window.value("save-name"), "40x30 (copy)");
    assert_eq!(window.saved().len(), 1);

    window.click("dialog-cancel");
    assert!(window.saver.lock().unwrap().is_cancelled());
    assert!(window.sees("save-progress"), "it has not stopped yet");
    window.saver.lock().unwrap().end(Saved::Cancelled);
    window.cx.run_until_parked();
    assert!(!window.sees("save-progress"));
    assert_announced(window.cx, "Dialog", "Save image");
    assert_eq!(focused(window.cx), "Name");
    for field in ["save-name", "save-folder", "save-width", "save-height"] {
        assert!(window.can_be_changed(field), "{field}");
    }
    window.press("escape");
    assert!(!window.sees("dialog"));
    assert_eq!(window.title(), "40x30.png - Leview");
}

/// P11/AC-5 and BR-08.
#[gpui::test]
fn closing_the_window_during_a_save_asks_first(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    assert!(window.cx.simulate_close(), "nothing is being saved yet");
    window.saver.lock().unwrap().hold = true;
    window.press("enter");
    assert!(!window.cx.simulate_close());
    assert_announced(window.cx, "Dialog", "Still saving");
    let text = "Closing now would cancel the save. The original won’t change either way.";
    assert_announced(window.cx, "Label", text);
    window.press("enter");
    assert!(window.sees("save-progress"), "it waits");
    assert!(!window.saver.lock().unwrap().is_cancelled());

    assert!(!window.cx.simulate_close());
    window.click("save-leave");
    assert!(window.saver.lock().unwrap().is_cancelled());
    assert_eq!(window.cx.windows().len(), 1, "until nothing is left of it");
    assert!(!window.cx.simulate_close());
    window.saver.lock().unwrap().end(Saved::Cancelled);
    window.cx.run_until_parked();
    assert!(window.cx.windows().is_empty());
}

#[gpui::test]
fn a_save_that_ends_while_it_is_asked_shows_the_copy(cx: &mut TestAppContext) {
    let mut window = open(
        "40x30.png",
        ImageInfo {
            format: FormatId::Png,
            ..JPEG
        },
        cx,
    );
    window.saver.lock().unwrap().hold = true;
    window.press("ctrl-s");
    window.write("save-name", "80x60");
    window.press("enter");
    assert!(!window.cx.simulate_close());
    window.saver.lock().unwrap().end(Saved::DONE);
    window.cx.run_until_parked();
    assert_eq!(window.title(), "80x60.png - Leview");
    assert!(!window.sees("dialog"));
    assert!(window.cx.simulate_close());
}

/// P11/AC-3.
#[gpui::test]
fn the_frame_on_screen_stays_and_is_the_one_that_is_saved(cx: &mut TestAppContext) {
    let info = ImageInfo {
        format: FormatId::Gif,
        animated: true,
        ..JPEG
    };
    let mut window = open("40x30.gif", info, cx);
    let send = |window: &mut Window, index| {
        let mut frame = Frame::free(pixels([40, 30]), Duration::from_millis(40));
        frame.index = index;
        let images = window.images.lock().unwrap();
        images.animations[0].unbounded_send(frame).unwrap();
        drop(images);
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(50));
        window.cx.run_until_parked();
    };
    send(&mut window, 0);
    send(&mut window, 1);
    assert_announced(window.cx, "Button", "Pause");
    window.press("ctrl-s");
    assert_eq!(window.images.lock().unwrap().pictures, [Some(1)]);
    // Behind the question it does not move.
    assert_announced(window.cx, "Button", "Play");
    window.press("escape");
    assert_announced(window.cx, "Button", "Pause");
}

#[gpui::test]
fn only_an_image_can_be_saved(cx: &mut TestAppContext) {
    for name in ["a.mp4", "a.mp3", "damaged.png"] {
        let mut window = open(name, JPEG, cx);
        assert!(!window.sees("save-as"), "{name}");
        window.press("ctrl-s");
        assert!(!window.sees("dialog"), "{name}");
        window
            .cx
            .simulate_resize(size(px(MIN_SIZE.width), px(MIN_SIZE.height)));
        window.click("more");
        assert!(!window.sees("more-save-as"), "{name}");
    }
}

/// The smallest window has all of it, in a dialog that scrolls.
#[gpui::test]
fn a_narrow_window_has_it_in_its_menu(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        let info = ImageInfo {
            has_alpha: true,
            bit_depth: 16,
            ..JPEG
        };
        let mut window = open_in(language, &["4000x3000.png"], info, cx);
        let smallest = size(px(MIN_SIZE.width), px(MIN_SIZE.height));
        window.cx.simulate_resize(smallest);
        assert!(!window.sees("save-as"));
        window.click("more");
        window.click("more-save-as");
        let dialog = window.cx.debug_bounds("dialog").unwrap();
        assert!(dialog.left() >= px(0.0) && dialog.right() <= smallest.width);
        for id in [
            "save-replace",
            "dialog-cancel",
            "dialog-accept",
            "save-format",
        ] {
            let bounds = window.cx.debug_bounds(id).unwrap();
            assert!(
                bounds.left() >= dialog.left() && bounds.right() <= dialog.right(),
                "{id} {language:?}"
            );
        }
        let buttons = window.cx.debug_bounds("dialog-accept").unwrap();
        assert!(buttons.bottom() <= smallest.height);
        window.press("escape");
        assert!(!window.sees("dialog"));
    }
}

#[gpui::test]
fn tab_goes_through_the_whole_dialog(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.press("ctrl-s");
    let mut order = vec![focused(window.cx)];
    loop {
        window.press("tab");
        let next = focused(window.cx);
        if next == order[0] {
            break;
        }
        order.push(next);
    }
    assert_eq!(
        order,
        [
            "Name",
            "Folder",
            "Change…",
            "JPEG",
            "Quality",
            "Width",
            "Proportion locked",
            "Height",
            "Replace original…",
            "Cancel",
            "Save as copy"
        ]
    );
}

/// Those of `design/screenshots/save-image-light.png`. The width of what has a text depends on the letters.
#[gpui::test]
fn the_dialog_has_the_measures_of_the_design(cx: &mut TestAppContext) {
    let mut window = open("4032x3024.png", JPEG, cx);
    window.cx.simulate_resize(size(px(1280.0), px(800.0)));
    window.press("ctrl-s");
    window.rest();
    let mut top_left = |id| {
        let bounds = window.cx.debug_bounds(id).unwrap();
        [bounds.left(), bounds.top()].map(f32::from)
    };
    for (id, place) in [
        ("dialog", [340.0, 159.0]),
        ("save-name", [365.0, 244.0]),
        ("save-folder", [365.0, 312.0]),
        ("save-format", [365.0, 380.0]),
        ("save-quality", [365.0, 452.0]),
        ("save-width", [365.0, 528.0]),
        ("save-lock", [505.0, 528.0]),
        ("save-height", [545.0, 528.0]),
        ("save-replace", [365.0, 584.0]),
    ] {
        assert_eq!(top_left(id), place, "{id}");
    }
    let dialog = window.cx.debug_bounds("dialog").unwrap();
    assert_eq!(dialog.size, size(px(600.0), px(482.0)));
}

/// A photo of a phone, which loses something when it is saved.
fn photo(attached: &[Attached]) -> ImageInfo {
    ImageInfo {
        attached: attached.to_vec(),
        ..JPEG
    }
}

impl Window<'_> {
    fn area(&mut self, id: &'static str) -> Bounds<Pixels> {
        self.cx.run_until_parked();
        let area = self.cx.debug_bounds(id);
        area.unwrap_or_else(|| panic!("there is no {id}"))
    }

    fn resize(&mut self, [width, height]: [f32; 2]) {
        self.cx.simulate_resize(size(px(width), px(height)));
        self.cx.run_until_parked();
    }
}

/// Whether all of it is in what is seen of that area.
fn is_in(what: Bounds<Pixels>, area: Bounds<Pixels>) -> bool {
    what.top() >= area.top() && what.bottom() <= area.bottom()
}

/// The second one is the smallest that the window can have.
const SMALL: [[f32; 2]; 3] = [[480.0, 400.0], [420.0, 480.0], [700.0, 500.0]];

#[gpui::test]
fn the_control_with_the_keyboard_is_in_sight_in_a_small_window(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", photo(&[Attached::Hdr]), cx);
    for small in SMALL {
        window.resize(small);
        window.press("ctrl-s");
        window.rest();
        for keys in ["tab", "shift-tab"] {
            for _ in 0..11 {
                window.press(keys);
                let name = focused(window.cx);
                let ring = window.area("focus-ring");
                let body = window.area("dialog-body");
                let below = window.area("dialog-cancel").top();
                assert!(body.bottom() <= below);
                let is_button = ["Replace original…", "Cancel", "Save as copy"];
                let is_seen = is_in(ring, body) || is_button.contains(&name.as_str());
                assert!(is_seen, "{name} at {small:?}: {ring:?} in {body:?}");
            }
        }
        window.press("escape");
    }
}

#[gpui::test]
fn the_wheel_can_leave_the_control_with_the_keyboard(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", JPEG, cx);
    window.resize(SMALL[0]);
    window.press("ctrl-s tab tab tab tab tab tab");
    assert_eq!(focused(window.cx), "Proportion locked");
    let before = window.area("save-name");
    let body = window.area("dialog-body");
    window.cx.simulate_event(ScrollEvent {
        position: body.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(1000.0))),
        ..ScrollEvent::default()
    });
    let after = window.area("save-name");
    assert!(after.top() > before.top() && is_in(after, body));
    window.cx.update(|window, _| window.refresh());
    assert_eq!(window.area("save-name"), after);
    // The next key shows it again.
    window.press("tab");
    let ring = window.area("focus-ring");
    assert!(is_in(ring, body));
}

/// P11/AC-4 and FR-18, with the longest texts.
#[gpui::test]
fn what_is_lost_is_in_sight_in_a_small_window(cx: &mut TestAppContext) {
    let hdr = photo(&[Attached::Hdr]);
    let mut window = open_in(Language::Spanish, &["40x30.png"], hdr, cx);
    window.images.lock().unwrap().carried = ExportMetadata {
        exif: vec![1],
        ..ExportMetadata::default()
    };
    for small in SMALL {
        window.resize(small);
        window.press("ctrl-s");
        window.rest();
        // The format may be out of sight, but not when the keyboard goes to it.
        window.press("tab tab tab end");
        window.rest();
        for id in ["save-without-hdr", "save-no-metadata"] {
            let notice = window.area(id);
            let notes = window.area("dialog-notes");
            assert!(
                is_in(notice, notes),
                "{id} at {small:?}: {notice:?} in {notes:?}"
            );
            assert!(notes.bottom() <= window.area("dialog-cancel").top());
            assert!(notes.top() >= window.area("dialog-body").bottom());
        }
        window.press("escape");
    }
}

/// The rest of what does not fit is read with the keyboard, and a bar says that there is more.
#[gpui::test]
fn notices_that_do_not_fit_can_be_read_with_the_keyboard(cx: &mut TestAppContext) {
    let all = [Attached::Video, Attached::Hdr, Attached::Depth];
    let mut window = open("40x30.png", photo(&all), cx);
    window.resize(SMALL[0]);
    window.press("ctrl-s");
    window.rest();
    let last = |window: &mut Window| window.area("save-without-depth");
    let notes = window.area("dialog-notes");
    assert!(window.sees("scroll-bar"));
    assert!(!is_in(last(&mut window), notes));
    window.press("tab tab tab tab tab tab tab tab");
    assert_eq!(focused(window.cx), "Notices");
    assert!(is_in(window.area("focus-ring"), notes));
    window.press("down");
    let after_one = last(&mut window);
    window.press("end");
    assert!(last(&mut window).top() <= after_one.top());
    assert!(is_in(last(&mut window), notes));
    window.press("home");
    assert!(!is_in(last(&mut window), notes));
    // Enter goes on accepting.
    window.press("enter");
    assert_eq!(window.saved().len(), 1);
}

#[gpui::test]
fn nothing_says_that_there_is_more_when_all_of_it_fits(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", photo(&[Attached::Hdr]), cx);
    window.press("ctrl-s");
    window.rest();
    assert!(!window.sees("scroll-bar"));
    window.resize(SMALL[0]);
    assert!(window.sees("scroll-bar"));
    window.resize([1000.0, 900.0]);
    assert!(!window.sees("scroll-bar"));
}

/// A question has no controls in its text.
#[gpui::test]
fn a_question_that_does_not_fit_is_read_with_the_keyboard(cx: &mut TestAppContext) {
    let all = [Attached::Video, Attached::Hdr, Attached::Depth];
    let mut window = open("40x30.png", photo(&all), cx);
    window.press("ctrl-s");
    window.rest();
    window.click("save-replace");
    assert!(!window.sees("scroll-bar"));
    window.resize([420.0, 260.0]);
    assert!(window.sees("scroll-bar"));
    window.press("tab");
    assert_eq!(focused(window.cx), "Replace 40x30.png?");
    let before = window.area("scroll-bar");
    window.press("end");
    assert!(window.area("scroll-bar").top() > before.top());
    window.press("tab");
    assert_eq!(focused(window.cx), "Cancel");
}

/// Enter is not for whoever only goes to read what is about to be lost.
#[gpui::test]
fn a_replacement_that_does_not_fit_is_not_accepted_while_it_is_read(cx: &mut TestAppContext) {
    let mut window = open("40x30.png", photo(&[Attached::Hdr]), cx);
    let there = vec![("lago.jpg", another(7))];
    window.saver.lock().unwrap().there = there;
    window.press("ctrl-s");
    window.rest();
    window.write("save-name", "lago");
    for (opens, title, buttons) in [
        (
            "save-replace",
            "Replace 40x30.png?",
            ["Cancel", "Replace original"],
        ),
        (
            "dialog-accept",
            "That name is already in use",
            ["Choose another name", "Overwrite"],
        ),
    ] {
        window.click(opens);
        window.resize([420.0, 200.0]);
        assert_read_with_the_keyboard(window.cx, title, &buttons);
        window.press("enter");
        assert_announced(window.cx, "Dialog", title);
        window.press("escape");
        assert_announced(window.cx, "Dialog", "Save image");
        window.resize([1000.0, 900.0]);
    }
    assert_eq!(window.saved(), [""; 0]);
}

#[gpui::test]
fn how_far_a_save_is_is_in_sight_in_a_small_window(cx: &mut TestAppContext) {
    let all = [Attached::Video, Attached::Hdr, Attached::Depth];
    let mut window = open("40x30.png", photo(&all), cx);
    window.saver.lock().unwrap().hold = true;
    window.resize(SMALL[0]);
    window.press("ctrl-s enter");
    let bar = window.area("save-progress");
    assert!(bar.bottom() <= window.area("dialog-cancel").top());
    assert!(bar.top() >= window.area("dialog-notes").bottom());
}
