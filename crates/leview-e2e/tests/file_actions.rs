//! What is done with a file from its window (FR-07), with the real workers and the real Recycle Bin.
//!
//! Every file that is deleted is a copy that the test makes in a temporary folder of its own. At the end each test takes
//! out of the Recycle Bin the files that were in its folder, and nothing else. No test copies, because it would take the place of what the user has in the
//! clipboard, and none opens File Explorer: both are checked by hand.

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

const IMAGE: &str = "image/sample.png";
const VIDEO: &str = "video/h264-aac.mp4";
const SONG: &str = "bench/song/Marea baja.mp3";
/// Others can read the file, and they can neither write nor delete it.
const FILE_SHARE_READ: u32 = 1;

/// Copies of samples in a folder of their own, which is removed at the end with what is left in it.
struct Folder(TrialFolder);

impl Folder {
    fn with(files: &[(&str, &str)]) -> Self {
        let folder = TrialFolder::new("e2e-files").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
        }
        Self(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A failure here would hide the one of the test.
        if let Err(error) = self.0.take_out_all() {
            println!("The copies may still be in the Recycle Bin: {error}");
        }
    }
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

/// Whether a control is in the window now.
fn is_there(leview: &Leview, id: &str) -> bool {
    let parts = leview.parts_of_window(&leview.window().unwrap()).unwrap();
    parts
        .iter()
        .any(|part| part.get_automation_id().is_ok_and(|other| other == id))
}

/// Presses Delete and waits for the question about a file.
#[track_caller]
fn ask(leview: &Leview, name: &str) {
    leview.press("{delete}").unwrap();
    let spanish = format!("¿Eliminar {name}?");
    let english = format!("Delete {name}?");
    wait_for_name(leview, "dialog", expected(&spanish, &english));
}

#[track_caller]
fn wait_for_deleted(leview: &Leview, name: &str) {
    let spanish = format!("{name} está en la Papelera de reciclaje");
    let english = format!("{name} is in the Recycle Bin");
    wait_for_name(leview, "file-notice", expected(&spanish, &english));
}

/// FR-07/AC-3.
#[test]
fn deleting_goes_through_the_folder_until_nothing_is_left() {
    let folder = Folder::with(&[(IMAGE, "a.png"), (IMAGE, "b.png"), (IMAGE, "c.png")]);
    let leview = Leview::start(&[folder.file("b.png")]).unwrap();
    leview.find("image").unwrap();

    ask(&leview, "b.png");
    leview.press("{esc}").unwrap();
    leview.find("image").unwrap();
    assert!(folder.file("b.png").exists());

    ask(&leview, "b.png");
    leview.click("dialog-accept").unwrap();
    wait_for_title(&leview, "c.png - Leview");
    wait_for_deleted(&leview, "b.png");
    assert!(!folder.file("b.png").exists());
    leview.click("file-notice-dismiss").unwrap();

    // The last one of the folder leaves its place to the one before it.
    leview.click("delete").unwrap();
    leview.find("dialog").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "a.png - Leview");
    ask(&leview, "a.png");
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "Leview");
    leview.find("open").unwrap();
    wait_for_deleted(&leview, "a.png");
    assert_eq!(fs::read_dir(folder.0.path()).unwrap().count(), 0);
}

/// P10/AC-1.
#[test]
fn a_video_and_a_song_are_deleted_while_they_play() {
    let folder = Folder::with(&[(VIDEO, "a.mp4"), (VIDEO, "b.mp4")]);
    let leview = Leview::start(&[folder.file("a.mp4")]).unwrap();
    leview.find("video").unwrap();
    ask(&leview, "a.mp4");
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "b.mp4 - Leview");
    wait_for_deleted(&leview, "a.mp4");
    assert!(!folder.file("a.mp4").exists());
    drop(leview);

    let folder = Folder::with(&[(SONG, "1.mp3"), (SONG, "2.mp3")]);
    let leview = Leview::start(&[folder.file("1.mp3")]).unwrap();
    leview.find("song-title").unwrap();
    ask(&leview, "1.mp3");
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "2.mp3 - Leview");
    wait_for_deleted(&leview, "1.mp3");
    assert!(!folder.file("1.mp3").exists());
    ask(&leview, "2.mp3");
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "Leview");
    assert!(!folder.file("2.mp3").exists());
}

/// P10/AC-2.
#[test]
fn a_file_that_another_program_uses_is_not_deleted() {
    for (sample, name, view) in [
        (IMAGE, "a.png", "image"),
        (VIDEO, "a.mp4", "video"),
        (SONG, "a.mp3", "song-title"),
    ] {
        let folder = Folder::with(&[(sample, name)]);
        let leview = Leview::start(&[folder.file(name)]).unwrap();
        leview.find(view).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(folder.file(name))
            .unwrap();
        ask(&leview, name);
        leview.press("{enter}").unwrap();
        let spanish = format!("No se pudo eliminar {name}. Otro programa lo está usando.");
        let english = format!("{name} couldn’t be deleted. Another program is using it.");
        wait_for_name(&leview, "file-notice", expected(&spanish, &english));
        assert!(folder.file(name).exists());
        leview.find(view).unwrap();
        wait_for_title(&leview, &format!("{name} - Leview"));

        // When the other program ends, it can be deleted.
        drop(lock);
        ask(&leview, name);
        leview.press("{enter}").unwrap();
        wait_for_title(&leview, "Leview");
        assert!(!folder.file(name).exists());
    }
}

/// FR-07/AC-4. A network folder has no Recycle Bin, and this computer can be one for itself if the account that runs
/// the tests administers it.
#[test]
fn without_a_recycle_bin_the_question_says_that_it_is_for_ever() {
    let folder = Folder::with(&[(IMAGE, "a.png")]);
    let local = folder.file("a.png");
    let through_network = local.to_string_lossy().replacen(':', "$", 1);
    let through_network = PathBuf::from(format!(r"\\localhost\{through_network}"));
    assert!(
        through_network.exists(),
        "this account cannot reach its own disk as a network folder: check it with another drive without a Recycle Bin"
    );
    let leview = Leview::start(&[through_network]).unwrap();
    leview.find("image").unwrap();
    leview.press("{delete}").unwrap();
    let title = expected(
        "¿Eliminar a.png de forma permanente?",
        "Delete a.png permanently?",
    );
    wait_for_name(&leview, "dialog", title);
    let accept = expected("Eliminar de forma permanente", "Delete permanently");
    wait_for_name(&leview, "dialog-accept", accept);
    leview.press("{esc}").unwrap();
    leview.find("image").unwrap();
    assert!(local.exists());
    leview.press("{delete}").unwrap();
    wait_for_name(&leview, "dialog", title);
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "Leview");
    assert!(!local.exists());
}

/// The actions are in the title bar, or in More when it is narrow.
#[test]
fn a_narrow_window_has_the_actions_in_its_menu() {
    let folder = Folder::with(&[(IMAGE, "a.png"), (VIDEO, "b.mp4"), (SONG, "c.mp3")]);
    for (name, view) in [
        ("a.png", "image"),
        ("b.mp4", "video"),
        ("c.mp3", "song-title"),
    ] {
        let leview = Leview::start(&[folder.file(name)]).unwrap();
        leview.find(view).unwrap();
        for id in ["copy", "delete"] {
            leview.find(id).unwrap();
        }
        leview.click("more").unwrap();
        leview.find("more-show").unwrap();
        assert!(!is_there(&leview, "more-copy") && !is_there(&leview, "more-delete"));
        leview.press("{esc}").unwrap();

        leview.resize(520.0, 560.0).unwrap();
        let moved = leview.wait_for("a title bar without the actions", || {
            (!is_there(&leview, "copy") && !is_there(&leview, "delete")).then_some(())
        });
        moved.unwrap();
        leview.click("more").unwrap();
        for id in ["more-copy", "more-show", "more-settings"] {
            leview.find(id).unwrap();
        }
        leview.click("more-delete").unwrap();
        leview.find("dialog").unwrap();
        leview.press("{esc}").unwrap();
        leview.find(view).unwrap();
        assert!(folder.file(name).exists());
    }
}
