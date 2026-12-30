//! Every row of the table of FR-45, in each view that has it, and what its control says of it.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use leview_e2e::{Leview, Picture};
use leview_win::recycle::TrialFolder;
use uiautomation::inputs::get_screen_size;
use uiautomation::patterns::{UIRangeValuePattern, UIWindowPattern};

/// Copies of samples, because one of the keys deletes. No test here says yes to it.
struct Files(TrialFolder);

impl Files {
    fn of(files: &[(&str, &str)]) -> Self {
        let folder = TrialFolder::new("e2e-keys").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
        }
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn count(&self) -> usize {
        fs::read_dir(self.0.path()).unwrap().count()
    }
}

/// Something that a key does, and what is seen then.
type Seen<'a> = &'a dyn Fn(&Leview) -> Option<bool>;

/// Presses the keys once and waits until it is seen.
#[track_caller]
fn does(leview: &Leview, keys: &str, what: &str, seen: Seen) {
    leview.press(keys).unwrap();
    let done = leview.wait_for(&format!("{what} after {keys}"), || {
        seen(leview)?.then_some(())
    });
    done.unwrap();
}

fn name(leview: &Leview, id: &str) -> Option<String> {
    leview.find(id).ok()?.get_name().ok()
}

fn is_there(leview: &Leview, id: &str) -> Option<bool> {
    let parts = leview.parts_of_window(&leview.window().ok()?).ok()?;
    let is_it = |other: String| other == id;
    Some(
        parts
            .iter()
            .any(|part| part.get_automation_id().is_ok_and(is_it)),
    )
}

fn number(leview: &Leview, id: &str) -> Option<f64> {
    let slider = leview.find(id).ok()?;
    slider
        .get_pattern::<UIRangeValuePattern>()
        .ok()?
        .get_value()
        .ok()
}

fn is_titled(leview: &Leview, file: &str) -> Option<bool> {
    Some(leview.titles().ok()? == [format!("{file} - Leview")])
}

fn is_enabled(leview: &Leview, id: &str) -> Option<bool> {
    leview.find(id).ok()?.is_enabled().ok()
}

fn is_full(leview: &Leview) -> Option<bool> {
    let window = leview.window().ok()?.get_bounding_rectangle().ok()?;
    let size = (
        window.get_right() - window.get_left(),
        window.get_bottom() - window.get_top(),
    );
    Some(size == get_screen_size().ok()?)
}

/// What the image, the video and the song share. `others` are the files before and after.
#[track_caller]
fn check_what_all_have(leview: &Leview, files: &Files, [before, file, after]: [&str; 3]) {
    let count = files.count();
    does(leview, "{pagedown}", "the next file", &|leview| {
        is_titled(leview, after)
    });
    does(leview, "{pageup}", "the file before", &|leview| {
        is_titled(leview, file)
    });
    does(leview, "{pageup}", "the first file", &|leview| {
        is_titled(leview, before)
    });
    does(leview, "{pagedown}", "the file again", &|leview| {
        is_titled(leview, file)
    });

    does(leview, "i", "the panel", &|leview| {
        is_there(leview, "info-panel")
    });
    does(leview, "i", "no panel", &|leview| {
        Some(!is_there(leview, "info-panel")?)
    });

    does(leview, "{delete}", "the question", &|leview| {
        is_there(leview, "dialog")
    });
    let title = name(leview, "dialog").unwrap();
    assert!(title.contains(file), "{title}");
    does(leview, "{esc}", "no question", &|leview| {
        Some(!is_there(leview, "dialog")?)
    });
    assert_eq!(files.count(), count);

    leview.press("{ctrl}o").unwrap();
    let dialog = leview.open_dialog().unwrap();
    dialog
        .get_pattern::<UIWindowPattern>()
        .unwrap()
        .close()
        .unwrap();
    leview.window().unwrap().set_focus().unwrap();
    // The dialog takes a moment to give the keyboard back.
    leview
        .wait_for("the keyboard", || leview.focused().ok().map(|_| ()))
        .unwrap();
    assert_eq!(is_titled(leview, file), Some(true));
}

/// Changes something while editing, and undoes, redoes and saves it with the keys, up to the dialog. Then it leaves.
#[track_caller]
fn check_editing(leview: &Leview, change: impl FnOnce(&Leview)) {
    leview
        .wait_for("a file that can be edited", || {
            is_enabled(leview, "edit")?.then_some(())
        })
        .unwrap();
    does(leview, "e", "the editor", &|leview| {
        is_there(leview, "edit-leave")
    });
    leview
        .wait_for("an editor that is ready", || {
            (!is_enabled(leview, "undo")?).then_some(())
        })
        .unwrap();
    change(leview);
    leview
        .wait_for("an edit", || is_enabled(leview, "undo")?.then_some(()))
        .unwrap();
    does(leview, "{ctrl}z", "the edit undone", &|leview| {
        Some(!is_enabled(leview, "undo")? && is_enabled(leview, "redo")?)
    });
    does(leview, "{ctrl}y", "the edit again", &|leview| {
        is_enabled(leview, "undo")
    });
    does(leview, "{ctrl}s", "the dialog", &|leview| {
        is_there(leview, "save-name")
    });
    does(leview, "{esc}", "the editor", &|leview| {
        Some(!is_there(leview, "save-name")?)
    });
    leview.click("edit-leave").unwrap();
    leview.click("dialog-other").unwrap();
    leview
        .wait_for("the end of the editor", || {
            (!is_there(leview, "edit-leave")?).then_some(())
        })
        .unwrap();
}

/// FR-45/AC-1, the column of the images.
#[test]
fn each_key_does_its_part_with_an_image() {
    let files = Files::of(&[
        ("image/animated.gif", "a.gif"),
        ("image/chart.png", "b.png"),
        ("image/sample.png", "c.png"),
    ]);
    let leview = Leview::start(&[files.path("b.png")]).unwrap();
    leview.find("zoom-level").unwrap();
    // The folder is read after the image.
    leview
        .wait_for("the other files", || {
            is_enabled(&leview, "next")?.then_some(())
        })
        .unwrap();
    check_what_all_have(&leview, &files, ["a.gif", "b.png", "c.png"]);
    does(&leview, "{right}", "the next image", &|leview| {
        is_titled(leview, "c.png")
    });
    does(&leview, "{left}", "the image before", &|leview| {
        is_titled(leview, "b.png")
    });

    let zoom = |leview: &Leview| -> Option<u32> {
        let text = name(leview, "zoom-level")?;
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    };
    let fitted = zoom(&leview).unwrap();
    does(&leview, "+", "a larger image", &|leview| {
        Some(zoom(leview)? > fitted)
    });
    let larger = zoom(&leview).unwrap();
    does(&leview, "-", "a smaller image", &|leview| {
        Some(zoom(leview)? < larger)
    });

    does(&leview, "{F11}", "full screen", &is_full);
    does(&leview, "{F11}", "the window", &|leview| {
        Some(!is_full(leview)?)
    });

    does(&leview, "{ctrl}p", "the preview", &|leview| {
        is_there(leview, "print-preview")
    });
    does(&leview, "{esc}", "no preview", &|leview| {
        Some(!is_there(leview, "print-preview")?)
    });
    does(&leview, "{ctrl}s", "the dialog", &|leview| {
        is_there(leview, "save-name")
    });
    does(&leview, "{esc}", "no dialog", &|leview| {
        Some(!is_there(leview, "save-name")?)
    });

    check_editing(&leview, |leview| {
        leview.click("tool-rotate").unwrap();
        leview.click("turn-right").unwrap();
    });

    drop(leview);

    let leview = Leview::start(&[files.path("a.gif")]).unwrap();
    leview.find("play").unwrap();
    let play = expected("Reproducir", "Play");
    let pause = expected("Pausa", "Pause");
    does(&leview, " ", "a still image", &|leview| {
        Some(name(leview, "play")? == play)
    });
    does(&leview, " ", "movement", &|leview| {
        Some(name(leview, "play")? == pause)
    });
    assert_eq!(files.count(), 3);
}

/// Leaves out the second half of a song.
#[track_caller]
fn trim(leview: &Leview) {
    let end = leview.find("trim-end").unwrap();
    let end = end.get_pattern::<UIRangeValuePattern>().unwrap();
    end.set_value(end.get_maximum().unwrap() / 2.0).unwrap();
}

/// What a video and a song share.
#[track_caller]
fn check_playback(leview: &Leview) {
    let play = expected("Reproducir", "Play");
    let pause = expected("Pausa", "Pause");
    leview
        .wait_for("playback", || {
            (number(leview, "timeline")? > 0.0).then_some(())
        })
        .unwrap();
    does(leview, " ", "a pause", &|leview| {
        Some(name(leview, "play")? == play)
    });
    let start = number(leview, "timeline").unwrap();
    does(leview, "{right}", "5 s more", &|leview| {
        Some((number(leview, "timeline")? - start - 5.0).abs() < 1.1)
    });
    does(leview, "{left}", "5 s less", &|leview| {
        Some((number(leview, "timeline")? - start).abs() < 1.1)
    });
    does(leview, " ", "playback", &|leview| {
        Some(name(leview, "play")? == pause)
    });
    leview.press(" ").unwrap();

    does(leview, "{up}", "some volume", &|leview| {
        Some(number(leview, "volume")? > 0.0)
    });
    let on = expected("Silenciar", "Mute");
    let off = expected("Activar el sonido", "Unmute");
    does(leview, "m", "silence", &|leview| {
        Some(name(leview, "mute")? == off)
    });
    does(leview, "m", "sound", &|leview| {
        Some(name(leview, "mute")? == on)
    });
    does(leview, "{down}", "no volume", &|leview| {
        Some(number(leview, "volume")? == 0.0)
    });
}

/// FR-45/AC-1, the column of the videos.
#[test]
fn each_key_does_its_part_with_a_video() {
    let files = Files::of(&[
        ("video/silent.mp4", "a.mp4"),
        ("video/long.mkv", "b.mkv"),
        ("video/silent.mp4", "c.mp4"),
    ]);
    let leview = Leview::start(&[files.path("b.mkv")]).unwrap();
    check_playback(&leview);
    check_what_all_have(&leview, &files, ["a.mp4", "b.mkv", "c.mp4"]);
    for keys in ["f", "{F11}"] {
        does(&leview, keys, "full screen", &is_full);
        does(&leview, keys, "the window", &|leview| {
            Some(!is_full(leview)?)
        });
    }
    check_editing(&leview, |leview| leview.click("turn-right").unwrap());
    assert_eq!(files.count(), 3);
}

/// FR-45/AC-1, the column of the music. A song has no full screen.
#[test]
fn each_key_does_its_part_with_a_song() {
    let files = Files::of(&[
        ("music/01 Costa sur.mp3", "a.mp3"),
        ("bench/song/Marea baja.mp3", "b.mp3"),
        ("music/06 Muelle 9.mp3", "c.mp3"),
    ]);
    let leview = Leview::start(&[files.path("b.mp3")]).unwrap();
    check_playback(&leview);
    check_what_all_have(&leview, &files, ["a.mp3", "b.mp3", "c.mp3"]);
    check_editing(&leview, trim);
    assert_eq!(files.count(), 3);
}

/// Checks that something appears when the pointer rests on a control, and leaves a picture of it in `target/tooltips` with
/// the keys that it has to show, for a person to look at. The interface tests of `leview` read the text of each tooltip; from
/// outside nothing can, because the library that speaks to UI Automation does not give the keys. The pointer comes from the
/// middle of `view`, which has none.
#[track_caller]
fn check_tooltip(leview: &Leview, view: &str, id: &str, keys: &str) {
    let window = leview.window().unwrap();
    leview.hover_at(view, [0.5, 0.5]).unwrap();
    sleep(Duration::from_millis(300));
    leview.hover(id).unwrap();
    sleep(Duration::from_millis(100));
    let before = Picture::of(&window).unwrap();
    let shown = leview.wait_for(&format!("the tooltip of {id}"), || {
        let after = Picture::of(&window).ok()?;
        let [width, height] = after.size();
        let changed = (0..width)
            .flat_map(|x| (0..height).map(move |y| (x, y)))
            .filter(|(x, y)| before.at(*x, *y) != after.at(*x, *y));
        (changed.count() > 200).then_some(())
    });
    shown.unwrap();
    // It may still be appearing.
    sleep(Duration::from_millis(300));
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tooltips");
    fs::create_dir_all(&folder).unwrap();
    let keys = match keys {
        "+" => "plus",
        "-" => "minus",
        keys => keys,
    };
    // It is part of the name of a file.
    let keys = keys.replace(" / ", " or ");
    let picture = folder.join(format!("{view}-{id}-{keys}.png"));
    Picture::of(&window).unwrap().save(&picture).unwrap();
}

/// Those of an editor that has something to undo.
#[track_caller]
fn check_editor_tooltips(leview: &Leview, view: &str) {
    let wait = |id: &str| {
        let is_ready = leview.wait_for(id, || is_enabled(leview, id)?.then_some(()));
        is_ready.unwrap();
    };
    wait("undo");
    wait("edit-save");
    check_tooltip(leview, view, "undo", "Ctrl+Z");
    check_tooltip(leview, view, "edit-save", "Ctrl+S");
    leview.click("undo").unwrap();
    wait("redo");
    check_tooltip(leview, view, "redo", "Ctrl+Y");
}

/// FR-45/AC-3.
#[test]
fn each_control_says_its_keys() {
    let left = expected("Izquierda", "Left");
    let right = expected("Derecha", "Right");
    let up = expected("Re Pág", "Page Up");
    let down = expected("Av Pág", "Page Down");
    let space = expected("Espacio", "Space");
    let delete = expected("Supr", "Delete");
    let nothing: [&str; 0] = [];
    let leview = Leview::start(&nothing).unwrap();
    check_tooltip(&leview, "window-close", "open", "Ctrl+O");
    drop(leview);

    let files = Files::of(&[
        ("image/animated.gif", "a.gif"),
        ("image/animated.gif", "b.gif"),
        ("image/animated.gif", "c.gif"),
    ]);
    let leview = Leview::start(&[files.path("b.gif")]).unwrap();
    leview.resize(1100.0, 760.0).unwrap();
    leview
        .wait_for("the other files", || {
            is_enabled(&leview, "next")?.then_some(())
        })
        .unwrap();
    // One that does not move, so that only the tooltip changes.
    leview.press(" ").unwrap();
    sleep(Duration::from_millis(300));
    for (id, keys) in [
        ("previous", left),
        ("next", right),
        ("play", space),
        ("zoom-out", "-"),
        ("zoom-in", "+"),
        ("full-screen", "F11"),
        ("info", "I"),
        ("save-as", "Ctrl+S"),
        ("copy", "Ctrl+C"),
        ("delete", delete),
    ] {
        check_tooltip(&leview, "image", id, keys);
    }
    // These two are only in the menu, which has their keys written.
    leview.click("more").unwrap();
    leview.find("more-print").unwrap();
    let menu = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tooltips/image-more.png");
    leview.screenshot().unwrap().save(&menu).unwrap();
    drop(leview);

    let files = Files::of(&[("image/chart.png", "a.png")]);
    let leview = Leview::start(&[files.path("a.png")]).unwrap();
    leview.resize(1100.0, 760.0).unwrap();
    check_tooltip(&leview, "image", "edit", "E");
    leview.click("edit").unwrap();
    leview.click("tool-rotate").unwrap();
    leview.click("turn-right").unwrap();
    check_editor_tooltips(&leview, "image");
    drop(leview);

    let files = Files::of(&[
        ("video/silent.mp4", "a.mp4"),
        ("video/long.mkv", "b.mkv"),
        ("video/silent.mp4", "c.mp4"),
    ]);
    let leview = Leview::start(&[files.path("b.mkv")]).unwrap();
    leview.resize(1100.0, 760.0).unwrap();
    leview
        .wait_for("playback", || {
            (number(&leview, "timeline")? > 0.0).then_some(())
        })
        .unwrap();
    leview.press(" ").unwrap();
    leview
        .wait_for("the other files", || {
            is_enabled(&leview, "next")?.then_some(())
        })
        .unwrap();
    for (id, keys) in [
        ("previous", up),
        ("next", down),
        ("play", space),
        ("mute", "M"),
        ("full-screen", "F11 / F"),
        ("info", "I"),
        ("edit", "E"),
        ("save-frame", expected("Ctrl+Mayús+S", "Ctrl+Shift+S")),
        ("delete", delete),
    ] {
        check_tooltip(&leview, "video", id, keys);
    }
    leview.click("edit").unwrap();
    leview.click("turn-right").unwrap();
    check_editor_tooltips(&leview, "video");
    drop(leview);

    let files = Files::of(&[
        ("bench/song/Marea baja.mp3", "a.mp3"),
        ("bench/song/Marea baja.mp3", "b.mp3"),
        ("bench/song/Marea baja.mp3", "c.mp3"),
    ]);
    let leview = Leview::start(&[files.path("b.mp3")]).unwrap();
    leview.resize(1100.0, 760.0).unwrap();
    leview.find("cover").unwrap();
    leview
        .wait_for("playback", || {
            (number(&leview, "timeline")? > 0.0).then_some(())
        })
        .unwrap();
    leview.press(" ").unwrap();
    leview
        .wait_for("the other files", || {
            is_enabled(&leview, "next")?.then_some(())
        })
        .unwrap();
    // A song has no full screen, and no frame to save.
    for (id, keys) in [
        ("previous", up),
        ("next", down),
        ("play", space),
        ("mute", "M"),
        ("info", "I"),
        ("edit", "E"),
        ("copy", "Ctrl+C"),
        ("delete", delete),
    ] {
        check_tooltip(&leview, "cover", id, keys);
    }
    leview.click("edit").unwrap();
    trim(&leview);
    check_editor_tooltips(&leview, "cover");
}

/// FR-45/AC-3: the sliders of the player, in both languages. The timeline has its keys beside the time under the pointer, over
/// which a video has a picture. A narrow window has no slider for the volume.
#[test]
fn the_sliders_of_the_player_say_their_keys() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tooltips");
    fs::create_dir_all(&folder).unwrap();
    for (language, theme) in [("es", "light"), ("en", "dark")] {
        for (file, view) in [
            ("video/keyframes-10s.mp4", "video"),
            ("bench/song/Marea baja.mp3", "cover"),
        ] {
            let settings = format!(
                r#"{{"version":1,"background":false,"volume":0,"language":"{language}","theme":"{theme}","update_check":false,"default_app_offer_done":true}}"#
            );
            let leview = Leview::start_with_settings(&[samples.join(file)], &settings).unwrap();
            leview
                .wait_for("playback", || {
                    (number(&leview, "timeline")? > 0.0).then_some(())
                })
                .unwrap();
            leview.press(" ").unwrap();
            for (size, width, height) in [("wide", 1100.0, 760.0), ("narrow", 420.0, 480.0)] {
                leview.resize(width, height).unwrap();
                sleep(Duration::from_millis(500));
                let keys = format!("{language}-{size}");
                // Its text comes at once, and the picture of a video a little later.
                leview.hover_at(view, [0.5, 0.5]).unwrap();
                sleep(Duration::from_millis(500));
                let before = leview.screenshot().unwrap();
                leview.hover("timeline").unwrap();
                sleep(Duration::from_millis(1_500));
                let after = leview.screenshot().unwrap();
                let [columns, rows] = after.size();
                let changed = (0..columns)
                    .flat_map(|x| (0..rows).map(move |y| (x, y)))
                    .filter(|(x, y)| before.at(*x, *y) != after.at(*x, *y));
                assert!(changed.count() > 200, "nothing over the timeline");
                let picture = folder.join(format!("{view}-timeline-{keys}.png"));
                after.save(&picture).unwrap();
                assert_eq!(is_there(&leview, "volume"), Some(size == "wide"));
                if size == "wide" {
                    check_tooltip(&leview, view, "volume", &keys);
                }
                if view == "video" {
                    check_tooltip(&leview, view, "full-screen", &keys);
                }
            }
        }
    }
}
