//! What the tests of the editor of a video and of a song share: copies of the samples, and how its window is asked and told.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use leview_e2e::Leview;
use leview_win::process::children;
use leview_win::recycle::TrialFolder;
use serde_json::Value;
use uiautomation::UIElement;
use uiautomation::patterns::UIRangeValuePattern;

use crate::common::expected;

/// A copy of a sample, alone in a folder of its own.
pub struct Media {
    pub folder: TrialFolder,
    pub path: PathBuf,
    bytes: Vec<u8>,
}

impl Media {
    /// The sample is said from the folder of all of them.
    pub fn of(sample: &str, name: &str) -> Self {
        Self::made(name, |path| {
            let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
            fs::copy(samples.join(sample), path).unwrap();
        })
    }

    /// A file that `make` writes.
    pub fn made(name: &str, make: impl FnOnce(&Path)) -> Self {
        let folder = TrialFolder::new("e2e-trim").unwrap();
        let path = folder.path().join(name);
        make(&path);
        Self {
            bytes: fs::read(&path).unwrap(),
            folder,
            path,
        }
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    pub fn beside(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn is_intact(&self) -> bool {
        fs::read(&self.path).unwrap() == self.bytes
    }

    /// Nothing else is in the folder, not even something temporary, and it is as it was.
    #[track_caller]
    pub fn is_alone(&self) {
        let own = self.path.file_name().unwrap().to_string_lossy();
        assert_eq!(self.names(), [own]);
        assert!(self.is_intact());
    }

    pub fn edit(&self) -> Leview {
        self.edit_with(Leview::start(&[&self.path]).unwrap())
    }

    /// Begins to edit it with E, once it can be edited.
    pub fn edit_with(&self, leview: Leview) -> Leview {
        wait_until_enabled(&leview, "edit");
        leview.press("e").unwrap();
        leview.find("trim-start").unwrap();
        wait_until_enabled(&leview, "trim-start-here");
        leview
    }

    /// Opens the dialog that saves an exact cut that takes some seconds.
    pub fn about_to_save_for_long(&self) -> Leview {
        let leview = self.edit();
        set(&leview, "trim-start", 1.0);
        leview.click("trim-exact").unwrap();
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        leview
    }

    /// Presses the main button of the dialog that saves, and waits until its file has begun to be made.
    #[track_caller]
    pub fn begin_long_save(&self, leview: &Leview) {
        leview.invoke("dialog-accept").unwrap();
        leview.find("save-progress").unwrap();
        leview
            .wait_for("a file that is not whole", || {
                self.names()
                    .iter()
                    .any(|name| name.ends_with(".leview-tmp"))
                    .then_some(())
            })
            .unwrap();
    }
}

/// The name of the copy that is suggested for what was cut, without its extension.
pub fn trimmed(name: &str) -> String {
    format!("{name} ({})", expected("recortado", "trimmed"))
}

#[track_caller]
pub fn wait_until_enabled(leview: &Leview, id: &str) {
    leview
        .wait_for(&format!("{id}, enabled"), || {
            leview.find(id).ok()?.is_enabled().ok()?.then_some(())
        })
        .unwrap();
}

/// Moves a handle as a screen reader does.
#[track_caller]
pub fn set(leview: &Leview, id: &str, seconds: f64) {
    let slider = leview.find(id).unwrap();
    let slider = slider.get_pattern::<UIRangeValuePattern>().unwrap();
    slider.set_value(seconds).unwrap();
    leview
        .wait_for(&format!("{id} at {seconds}"), || {
            ((seconds_at(leview, id)? - seconds).abs() < 0.001).then_some(())
        })
        .unwrap();
}

pub fn seconds_at(leview: &Leview, id: &str) -> Option<f64> {
    let slider = leview.find(id).ok()?;
    let slider = slider.get_pattern::<UIRangeValuePattern>().ok()?;
    slider.get_value().ok()
}

/// The part that is kept, from 0:12 to 0:25.
#[track_caller]
pub fn choose_part(leview: &Leview) {
    set(leview, "trim-start", 12.0);
    set(leview, "trim-end", 25.0);
}

#[track_caller]
pub fn wait_for_name(leview: &Leview, id: &str, wanted: &str) {
    let named = leview.wait_for(&format!("{id} with the name {wanted}"), || {
        (leview.find(id).ok()?.get_name().ok()? == wanted).then_some(())
    });
    if let Err(error) = named {
        panic!("it says {:?}\n{error}", name(leview, id));
    }
}

pub fn name(leview: &Leview, id: &str) -> String {
    leview.find(id).unwrap().get_name().unwrap()
}

#[track_caller]
pub fn wait_for_title(leview: &Leview, title: &str) {
    let has_it = leview.wait_for(&format!("the title {title}"), || {
        (leview.titles().ok()? == [title]).then_some(())
    });
    has_it.unwrap();
}

/// Whether it is there now, without waiting.
pub fn has(leview: &Leview, id: &str) -> bool {
    let parts = leview.parts_of_window(&leview.window().unwrap()).unwrap();
    parts
        .iter()
        .any(|part| part.get_automation_id().is_ok_and(|its| its == id))
}

#[track_caller]
pub fn wait_until_gone(leview: &Leview, id: &str) {
    leview
        .wait_for(&format!("the end of {id}"), || {
            (!has(leview, id)).then_some(())
        })
        .unwrap();
}

/// All that a dialog says, in order.
pub fn said_in_dialog(leview: &Leview) -> String {
    let parts = leview.parts_of("dialog").unwrap();
    let names = parts.iter().filter_map(|part| part.get_name().ok());
    names.collect::<Vec<_>>().join("\n")
}

pub fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../native/cache/ffmpeg")
        .join(name)
}

/// What `ffprobe` says of a file, its tracks and how long it is.
pub fn probe(path: &Path) -> Value {
    let output = Command::new(tool("ffprobe.exe"))
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The kind and the codec of each track.
pub fn tracks(path: &Path) -> Vec<String> {
    let told = probe(path);
    let one = |stream: &Value| {
        let text = |key: &str| stream[key].as_str().unwrap_or_default().to_owned();
        format!("{} {}", text("codec_type"), text("codec_name"))
    };
    told["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(one)
        .collect()
}

/// The `ffmpeg.exe` that this Leview has started.
pub fn ffmpeg_of(leview: &Leview) -> Option<u32> {
    children(leview.process()).ok()?.into_iter().find(|id| {
        let output = Command::new("tasklist")
            .args(["/FO", "CSV", "/NH", "/FI", &format!("PID eq {id}")])
            .output();
        output.is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains("ffmpeg.exe"))
    })
}

/// Ends only the `ffmpeg.exe` of this Leview, as if it had failed.
#[track_caller]
pub fn end_ffmpeg(leview: &Leview) {
    let ffmpeg = leview.wait_for("ffmpeg.exe", || ffmpeg_of(leview)).unwrap();
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &ffmpeg.to_string()])
        .output();
    assert!(ended.unwrap().status.success());
}

/// How much of the rectangle of a window, at each of its sides, is only for Windows to resize it. In a window with room
/// enough, the last button ends where the rest begins.
fn border(leview: &Leview) -> i32 {
    leview.resize(800.0, 560.0).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let bounds = |part: UIElement| part.get_bounding_rectangle().unwrap();
    let close = bounds(leview.find("window-close").unwrap());
    let border = bounds(leview.window().unwrap()).get_right() - close.get_right();
    assert!((0..30).contains(&border), "{border}");
    border
}

/// Which of these controls, and of those that every editor has, are not whole inside the window in the least widths. The
/// panel is open while they are looked at, and `look` runs before it is.
pub fn outside(leview: &Leview, ids: &[&str], look: impl Fn()) -> Vec<String> {
    let mut outside = Vec::new();
    let border = border(leview);
    for width in [420.0, 440.0, 480.0] {
        leview.resize(width, 560.0).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        look();
        leview.toggle("edit-panel-open").unwrap();
        leview.find("trim-quick").unwrap();
        let window = leview.window().unwrap().get_bounding_rectangle().unwrap();
        let shared = [
            "undo",
            "redo",
            "edit-panel-open",
            "edit-leave",
            "edit-save",
            "window-minimise",
            "window-maximise",
            "window-close",
            "trim-quick",
            "trim-exact",
            "trim-start",
            "trim-end",
            "play",
            "trim-play",
            "trim-selected",
            "trim-start-here",
            "trim-end-here",
        ];
        for id in shared.iter().chain(ids) {
            let bounds = leview.find(id).unwrap().get_bounding_rectangle().unwrap();
            if bounds.get_left() < window.get_left() + border
                || bounds.get_right() > window.get_right() - border
                || bounds.get_bottom() > window.get_bottom()
            {
                outside.push(format!("{id} at {width}: {bounds} of {window}"));
            }
        }
        leview.toggle("edit-panel-open").unwrap();
    }
    outside
}
