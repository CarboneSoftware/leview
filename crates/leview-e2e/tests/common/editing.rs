//! What the tests of the image editor share: copies of the samples, and how its window is asked and told.

use std::fs;
use std::path::{Path, PathBuf};

use leview_e2e::Leview;
use leview_win::recycle::TrialFolder;
use uiautomation::patterns::{UIRangeValuePattern, UIWindowPattern};
use uiautomation::types::WindowVisualState;

use crate::common::expected;

/// Copies of samples in a folder of their own.
pub struct Folder {
    pub folder: TrialFolder,
    /// The first one.
    pub path: PathBuf,
    bytes: Vec<u8>,
}

impl Folder {
    /// Each one is a sample and the name of its copy.
    pub fn of(files: &[(&str, &str)]) -> Self {
        let folder = TrialFolder::new("e2e-edit").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/image");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
        }
        let path = folder.path().join(files[0].1);
        Self {
            bytes: fs::read(&path).unwrap(),
            folder,
            path,
        }
    }

    /// The test card alone. It has 1200 x 900 pixels.
    pub fn chart() -> Self {
        Self::of(&[("chart.png", "a.png")])
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    pub fn is_intact(&self) -> bool {
        fs::read(&self.path).unwrap() == self.bytes
    }

    /// Opens the first one and begins to edit it with E.
    pub fn edit(&self) -> Leview {
        let leview = Leview::start(&[&self.path]).unwrap();
        leview.find("image").unwrap();
        leview.press("e").unwrap();
        leview.find("crop-frame").unwrap();
        leview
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

/// Moves a slider as a screen reader does.
pub fn set(leview: &Leview, id: &str, value: f64) {
    let slider = leview.find(id).unwrap();
    let slider = slider.get_pattern::<UIRangeValuePattern>().unwrap();
    slider.set_value(value).unwrap();
}

pub fn maximise(leview: &Leview) {
    let window = leview.window().unwrap();
    let window = window.get_pattern::<UIWindowPattern>().unwrap();
    window
        .set_window_visual_state(WindowVisualState::Maximized)
        .unwrap();
    let is_so = leview.wait_for("the maximised window", || {
        leview.is_maximised().ok()?.then_some(())
    });
    is_so.unwrap();
}

pub fn edited() -> &'static str {
    expected("a (editada)", "a (edited)")
}
