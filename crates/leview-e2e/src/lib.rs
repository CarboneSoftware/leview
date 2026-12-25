//! Drives the real `leview.exe` for the end-to-end tests, through UI Automation (decision 0014).
//!
//! The tests open real windows, so they run one at a time and with nobody using the computer:
//! `cargo test -p leview-e2e -- --test-threads=1`.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use std::{env, fs, io};

use anyhow::{Context, anyhow, bail};
use leview_win::process::children;
use leview_win::window::front_program;
use serde_json::Value;
use uiautomation::core::UICondition;
use uiautomation::inputs::{Keyboard, Mouse, MouseButton};
use uiautomation::patterns::{
    UIInvokePattern, UITransformPattern, UIValuePattern, UIWindowPattern,
};
use uiautomation::screenshots::Screenshot;
use uiautomation::types::{ControlType, Point, TreeScope, UIProperty, WindowVisualState};
use uiautomation::variants::Variant;
use uiautomation::{UIAutomation, UIElement};

/// Longest wait for something that has to happen.
const TIMEOUT: Duration = Duration::from_secs(20);
const INTERVAL: Duration = Duration::from_millis(50);

/// A running Leview with a data folder of its own. Its process always ends with this value.
pub struct Leview {
    process: Child,
    folder: PathBuf,
    automation: UIAutomation,
}

impl Leview {
    /// Starts Leview with these arguments and waits for its first window.
    pub fn start<A: AsRef<OsStr>>(args: &[A]) -> anyhow::Result<Self> {
        // The tests make no sound.
        Self::start_with_settings(args, r#"{"version":1,"volume":0}"#)
    }

    /// The same with this `settings.json`, whose volume has to be 0 or very low.
    pub fn start_with_settings<A: AsRef<OsStr>>(
        args: &[A],
        settings: &str,
    ) -> anyhow::Result<Self> {
        let exe = executable()?;
        let folder = new_folder()?;
        fs::create_dir_all(folder.join("data"))?;
        fs::write(folder.join("data/settings.json"), settings)?;
        let automation = UIAutomation::new()?;
        let process = Command::new(&exe)
            .args(args)
            .env("LEVIEW_DATA_DIR", folder.join("data"))
            .env("LEVIEW_TRACE", folder.join("trace.jsonl"))
            .spawn()
            .with_context(|| format!("{} cannot start", exe.display()))?;
        let leview = Self {
            process,
            folder,
            automation,
        };
        // Windows may leave the window of a program started from a terminal behind the others.
        leview.window()?.set_focus()?;
        Ok(leview)
    }

    /// The first window of this Leview.
    pub fn window(&self) -> anyhow::Result<UIElement> {
        let windows = self.windows()?;
        let desktop = self.automation.get_root_element()?;
        self.wait_for("the window of Leview", || {
            desktop.find_first(TreeScope::Children, &windows).ok()
        })
    }

    /// The window with this title, when there are several.
    pub fn titled(&self, title: &str) -> anyhow::Result<UIElement> {
        let name = self.automation.create_property_condition(
            UIProperty::Name,
            Variant::from(title),
            None,
        )?;
        let both = self
            .automation
            .create_and_condition(self.windows()?, name)?;
        let desktop = self.automation.get_root_element()?;
        self.wait_for(title, || {
            desktop.find_first(TreeScope::Children, &both).ok()
        })
    }

    /// Starts Leview once more with the same data folder, as a double click does while it is running, and
    /// waits until that process has handed over its files.
    pub fn start_later<A: AsRef<OsStr>>(&self, args: &[A]) -> anyhow::Result<()> {
        let mut later = Command::new(executable()?)
            .args(args)
            .env("LEVIEW_DATA_DIR", self.folder.join("data"))
            .env("LEVIEW_TRACE", self.folder.join("trace.jsonl"))
            .spawn()?;
        let ended = poll(|| later.try_wait().ok().flatten());
        if ended.is_none() {
            let _ = later.kill();
            let _ = later.wait();
        }
        match ended {
            Some(status) if status.success() => Ok(()),
            _ => Err(self.missing("the end of the later process")),
        }
    }

    /// The process that has the windows.
    pub fn process(&self) -> u32 {
        self.process.id()
    }

    /// What the windows of this Leview have in common. The small names that Windows shows over the buttons
    /// of a title bar belong to the process too, but they are not of the type `Window`.
    fn windows(&self) -> anyhow::Result<UICondition> {
        let process = self.automation.create_property_condition(
            UIProperty::ProcessId,
            Variant::from(i32::try_from(self.process.id())?),
            None,
        )?;
        let window = self.automation.create_property_condition(
            UIProperty::ControlType,
            Variant::from(ControlType::Window as i32),
            None,
        )?;
        Ok(self.automation.create_and_condition(process, window)?)
    }

    /// The control with this identifier, which does not depend on the language.
    pub fn find(&self, id: &str) -> anyhow::Result<UIElement> {
        let condition = self.automation.create_property_condition(
            UIProperty::AutomationId,
            Variant::from(id),
            None,
        )?;
        let window = self.window()?;
        self.wait_for(id, || {
            window.find_first(TreeScope::Descendants, &condition).ok()
        })
    }

    /// The control of one window with this identifier, when there are several.
    pub fn find_in(&self, window: &UIElement, id: &str) -> anyhow::Result<UIElement> {
        let condition = self.automation.create_property_condition(
            UIProperty::AutomationId,
            Variant::from(id),
            None,
        )?;
        self.wait_for(id, || {
            window.find_first(TreeScope::Descendants, &condition).ok()
        })
    }

    /// Something with this name, for what has no identifier.
    pub fn find_named(&self, name: &str) -> anyhow::Result<UIElement> {
        let condition = self.automation.create_property_condition(
            UIProperty::Name,
            Variant::from(name),
            None,
        )?;
        let window = self.window()?;
        self.wait_for(name, || {
            window.find_first(TreeScope::Descendants, &condition).ok()
        })
    }

    /// Presses a control as a screen reader does, without the pointer.
    pub fn invoke(&self, id: &str) -> anyhow::Result<()> {
        Ok(self.find(id)?.get_pattern::<UIInvokePattern>()?.invoke()?)
    }

    /// Clicks a control with the pointer. It refuses to if another program covers the control, so
    /// that a test never presses something of the user.
    pub fn click(&self, id: &str) -> anyhow::Result<()> {
        self.move_over(id)?;
        Ok(Mouse::default().click_button(MouseButton::LEFT)?)
    }

    /// Leaves the pointer over a control, without pressing.
    pub fn hover(&self, id: &str) -> anyhow::Result<()> {
        self.move_over(id)
    }

    /// Takes the pointer to a control and looks again at what is under it, because another window may have
    /// come in front meanwhile, or somebody may have moved the pointer.
    fn move_over(&self, id: &str) -> anyhow::Result<()> {
        Mouse::default().move_to(&self.uncovered_point(id)?)?;
        let bounds = self.find(id)?.get_bounding_rectangle()?;
        let pointer = Mouse::get_cursor_pos()?;
        let over = (bounds.get_left()..bounds.get_right()).contains(&pointer.get_x())
            && (bounds.get_top()..bounds.get_bottom()).contains(&pointer.get_y());
        if !over {
            bail!("the pointer is not over {id}");
        }
        self.require_ours(pointer, id)
    }

    /// Leaves the pointer over a point of a control, given as parts of its width and height.
    pub fn hover_at(&self, id: &str, at: [f64; 2]) -> anyhow::Result<()> {
        let point = self.point_in(id, at)?;
        self.require_ours(point, id)?;
        Mouse::default().move_to(&point)?;
        // Again, because something may have come in front meanwhile, or somebody may have moved the pointer.
        let pointer = Mouse::get_cursor_pos()?;
        if pointer.get_x().abs_diff(point.get_x()) > 2
            || pointer.get_y().abs_diff(point.get_y()) > 2
        {
            bail!("the pointer is not where it was taken, over {id}");
        }
        self.require_ours(pointer, id)
    }

    /// Clicks a point of a control with the pointer.
    pub fn click_at(&self, id: &str, at: [f64; 2]) -> anyhow::Result<()> {
        self.hover_at(id, at)?;
        Ok(Mouse::default().click_button(MouseButton::LEFT)?)
    }

    pub fn double_click_at(&self, id: &str, at: [f64; 2]) -> anyhow::Result<()> {
        self.hover_at(id, at)?;
        // With the waits of the default one, it is slower than what Windows takes for a double click.
        Ok(Mouse::new()
            .interval(20)
            .double_click_button(MouseButton::LEFT)?)
    }

    /// Drags the pointer from a point of a control to another point of it.
    pub fn drag_in(&self, id: &str, from: [f64; 2], to: [f64; 2]) -> anyhow::Result<()> {
        let end = self.point_in(id, to)?;
        self.require_ours(end, id)?;
        self.hover_at(id, from)?;
        Ok(Mouse::new()
            .move_time(1_000)
            .drag_to(MouseButton::LEFT, &end)?)
    }

    fn point_in(&self, id: &str, [across, down]: [f64; 2]) -> anyhow::Result<Point> {
        let bounds = self.find(id)?.get_bounding_rectangle()?;
        let part = |from: i32, to: i32, part: f64| from + (f64::from(to - from) * part) as i32;
        Ok(Point::new(
            part(bounds.get_left(), bounds.get_right(), across),
            part(bounds.get_top(), bounds.get_bottom(), down),
        ))
    }

    /// The middle of a control, if this Leview is what the pointer would find there.
    fn uncovered_point(&self, id: &str) -> anyhow::Result<Point> {
        let point = self.find(id)?.get_click_point()?;
        self.require_ours(point, id)?;
        Ok(point)
    }

    fn require_ours(&self, point: Point, id: &str) -> anyhow::Result<()> {
        let under = self
            .automation
            .element_from_point(point)?
            .get_process_id()?;
        // The picture of a video is a window of its worker, inside the one of Leview.
        if under != self.process.id() && !children(self.process.id())?.contains(&under) {
            bail!("another program covers {id}");
        }
        Ok(())
    }

    /// Types keys, written as `uiautomation` does: `{Tab}`, `{Ctrl}o`. It refuses to if another
    /// program has the keyboard, so that a test never types in something of the user.
    pub fn press(&self, keys: &str) -> anyhow::Result<()> {
        self.focused()?;
        Ok(Keyboard::new().send_keys(keys)?)
    }

    /// The control that has the keyboard, which must be of this Leview.
    pub fn focused(&self) -> anyhow::Result<UIElement> {
        let focused = self.automation.get_focused_element()?;
        if focused.get_process_id()? != self.process.id() {
            bail!("another program has the keyboard: {}", in_front());
        }
        Ok(focused)
    }

    /// Chooses a file in the Open dialog of Windows, which must be open or about to.
    pub fn choose(&self, file: &Path) -> anyhow::Result<()> {
        let class = self.automation.create_property_condition(
            UIProperty::ClassName,
            Variant::from("#32770"),
            None,
        )?;
        let window = self.window()?;
        let dialog = self.wait_for("the Open dialog", || {
            window.find_first(TreeScope::Descendants, &class).ok()
        })?;
        // The identifiers that the dialog of Windows gives to its file name and its Open button.
        let part = |id: &str, class: &str| {
            let id = self.automation.create_property_condition(
                UIProperty::AutomationId,
                Variant::from(id),
                None,
            )?;
            let class = self.automation.create_property_condition(
                UIProperty::ClassName,
                Variant::from(class),
                None,
            )?;
            let both = self.automation.create_and_condition(id, class)?;
            self.wait_for("a part of the Open dialog", || {
                dialog.find_first(TreeScope::Descendants, &both).ok()
            })
        };
        let name = file.to_str().context("the path is not Unicode")?;
        part("1148", "Edit")?
            .get_pattern::<UIValuePattern>()?
            .set_value(name)?;
        part("1", "Button")?
            .get_pattern::<UIInvokePattern>()?
            .invoke()?;
        Ok(())
    }

    /// Drags files with the pointer from a small window that it opens inside the edges of this one, and
    /// drops them on a control. `held` runs while they are over the window. The pointer never leaves this
    /// Leview, so nothing can be dropped on a program of the user.
    pub fn drop_files(
        &self,
        files: &[&Path],
        on: &str,
        held: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let target = self.uncovered_point(on)?;
        let bounds = self.window()?.get_bounding_rectangle()?;
        let (left, top) = (bounds.get_left() + 60, bounds.get_top() + 120);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("drag-source.ps1");
        let mut source = Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(script)
            .args([left.to_string(), top.to_string()])
            .args(files)
            .stdout(Stdio::piped())
            .spawn()?;
        let result = self.drag_from(&Point::new(left + 30, top + 30), &target, source.id(), held);
        let under = self.program_at(target);
        // It ends by itself after the drop.
        sleep(Duration::from_millis(500));
        // Both fail if it has already ended, which is the good case.
        let _ = source.kill();
        let _ = source.wait();
        let mut said = String::new();
        if let Some(mut output) = source.stdout.take() {
            output.read_to_string(&mut said)?;
        }
        result?;
        if !said.contains("ended with Copy") {
            bail!("the files were not dropped\nUnder the pointer: {under}\nThe drag:\n{said}");
        }
        Ok(())
    }

    /// The process of what is at a point of the screen.
    fn program_at(&self, point: Point) -> String {
        self.automation
            .element_from_point(point)
            .and_then(|element| element.get_process_id())
            .map_or_else(|error| error.to_string(), |id| format!("process {id}"))
    }

    fn drag_from(
        &self,
        start: &Point,
        end: &Point,
        source: u32,
        held: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.wait_for("the window to drag from", || {
            let under = self.automation.element_from_point(*start).ok()?;
            (under.get_process_id().ok()? == source).then_some(())
        })?;
        let (start, end) = (*start, *end);
        let pointer = spawn(move || {
            let mouse = Mouse::new().move_time(3_000);
            Mouse::set_cursor_pos(&start)?;
            mouse.drag_to(MouseButton::LEFT, &end)
        });
        let result = held();
        // Wait for the button to be released, whatever happened meanwhile.
        match pointer.join() {
            Ok(moved) => moved?,
            Err(_) => bail!("the pointer could not drag"),
        }
        result
    }

    /// Asks Windows for a window of this size, in real pixels. The window may not go below its minimum.
    pub fn resize(&self, width: f64, height: f64) -> anyhow::Result<()> {
        Ok(self
            .window()?
            .get_pattern::<UITransformPattern>()?
            .resize(width, height)?)
    }

    /// An empty file of this test, removed at its end.
    pub fn new_file(&self, name: &str) -> anyhow::Result<PathBuf> {
        let path = self.folder.join(name);
        fs::write(&path, "")?;
        Ok(path)
    }

    /// How many windows this Leview has.
    pub fn window_count(&self) -> anyhow::Result<usize> {
        let desktop = self.automation.get_root_element()?;
        Ok(desktop
            .find_all(TreeScope::Children, &self.windows()?)?
            .len())
    }

    /// Everything inside a control.
    pub fn parts_of(&self, id: &str) -> anyhow::Result<Vec<UIElement>> {
        let all = self.automation.create_true_condition()?;
        Ok(self.find(id)?.find_all(TreeScope::Descendants, &all)?)
    }

    /// Everything inside a window.
    pub fn parts_of_window(&self, window: &UIElement) -> anyhow::Result<Vec<UIElement>> {
        let all = self.automation.create_true_condition()?;
        Ok(window.find_all(TreeScope::Descendants, &all)?)
    }

    /// How many pixels in and just around a control have this colour, given as `0xRRGGBB`.
    pub fn count_around(&self, id: &str, colour: u32) -> anyhow::Result<usize> {
        const MARGIN: i32 = 6;
        let window = self.window()?.get_bounding_rectangle()?;
        let bounds = self.find(id)?.get_bounding_rectangle()?;
        let columns = bounds.get_left() - window.get_left() - MARGIN
            ..bounds.get_right() - window.get_left() + MARGIN;
        let rows = bounds.get_top() - window.get_top() - MARGIN
            ..bounds.get_bottom() - window.get_top() + MARGIN;
        let picture = self.screenshot()?;
        let [_, r, g, b] = colour.to_be_bytes();
        let width = usize::try_from(window.get_right() - window.get_left())?;
        Ok(picture
            .pixels
            .chunks(width)
            .zip(0..)
            .filter(|(_, y)| rows.contains(y))
            .flat_map(|(row, _)| row.iter().zip(0..))
            .filter(|(pixel, x)| columns.contains(x) && pixel[..3] == [r, g, b])
            .count())
    }

    pub fn is_maximised(&self) -> anyhow::Result<bool> {
        let window = self.window()?.get_pattern::<UIWindowPattern>()?;
        Ok(window.get_window_visual_state()? == WindowVisualState::Maximized)
    }

    /// A picture of the window as it is on screen, with the invisible border that Windows leaves
    /// around it to resize it.
    pub fn screenshot(&self) -> anyhow::Result<Picture> {
        Picture::of(&self.window()?)
    }

    /// Asks the window to close, as Alt+F4 does.
    pub fn close(&self) -> anyhow::Result<()> {
        Ok(self.window()?.get_pattern::<UIWindowPattern>()?.close()?)
    }

    /// Waits until the process ends by itself.
    pub fn wait_for_exit(&mut self) -> anyhow::Result<ExitStatus> {
        let ended = poll(|| self.process.try_wait().ok().flatten());
        ended.ok_or_else(|| self.missing("the end of leview.exe"))
    }

    /// Repeats `attempt` until it gives something.
    pub fn wait_for<T>(&self, what: &str, attempt: impl FnMut() -> Option<T>) -> anyhow::Result<T> {
        poll(attempt).ok_or_else(|| self.missing(what))
    }

    /// The error of something that did not happen, with what may explain it.
    fn missing(&self, what: &str) -> anyhow::Error {
        let pointer = Mouse::get_cursor_pos().map_or_else(
            |_| "in an unknown place".to_owned(),
            |point| format!("at {}, {}", point.get_x(), point.get_y()),
        );
        let front = in_front();
        anyhow!(
            "{what} did not appear in {} s\nPointer: {pointer}\nIn front: {front}\nThis Leview: process {}\nEvents:\n{}",
            TIMEOUT.as_secs(),
            self.process.id(),
            self.trace().unwrap_or_else(|error| error.to_string())
        )
    }

    /// What `settings.json` has now.
    pub fn settings(&self) -> anyhow::Result<Value> {
        let text = fs::read_to_string(self.folder.join("data/settings.json"))?;
        Ok(serde_json::from_str(&text)?)
    }

    fn trace(&self) -> io::Result<String> {
        fs::read_to_string(self.folder.join("trace.jsonl"))
    }

    /// The names of the events recorded until now, in order.
    pub fn events(&self) -> anyhow::Result<Vec<String>> {
        self.trace()?
            .lines()
            .map(|line| {
                let event: Value = serde_json::from_str(line)?;
                Ok(event["event"]
                    .as_str()
                    .context("an event without a name")?
                    .to_owned())
            })
            .collect()
    }
}

impl Drop for Leview {
    fn drop(&mut self) {
        // Both fail if the process has already ended, which is the good case.
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// What Windows does now for the whole desktop, whoever asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desktop {
    pub shows_pointer: bool,
    /// Some program asks for the screen not to turn off.
    pub keeps_screen_on: bool,
}

impl Desktop {
    /// It takes about a second.
    pub fn now() -> anyhow::Result<Self> {
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("desktop-state.ps1"))
            .output()?;
        let said = String::from_utf8_lossy(&output.stdout);
        match said.split_whitespace().collect::<Vec<_>>()[..] {
            [
                pointer @ ("shown" | "hidden"),
                screen @ ("kept-on" | "free"),
            ] => Ok(Self {
                shows_pointer: pointer == "shown",
                keeps_screen_on: screen == "kept-on",
            }),
            _ => bail!(
                "the state of the desktop is not known: {said}{}",
                String::from_utf8_lossy(&output.stderr)
            ),
        }
    }
}

/// The pixels of a window.
pub struct Picture {
    source: Screenshot,
    /// Red, green, blue and alpha, by rows from the top.
    pixels: Vec<[u8; 4]>,
}

impl Picture {
    /// What is on screen where this window or control is. Another window in front would be in it.
    pub fn of(element: &UIElement) -> anyhow::Result<Self> {
        let source = element.screenshot()?;
        let pixels = source.to_rgba().pixels().as_chunks::<4>().0.to_vec();
        Ok(Self { source, pixels })
    }

    pub fn size(&self) -> [u32; 2] {
        [self.source.width(), self.source.height()]
    }

    /// Red, green and blue of a pixel, counted from the top left one.
    pub fn at(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.source.width() {
            return None;
        }
        let index = y as usize * self.source.width() as usize + x as usize;
        let [r, g, b, _] = *self.pixels.get(index)?;
        Some([r, g, b])
    }

    /// How many pixels have this colour, given as `0xRRGGBB`.
    pub fn count(&self, colour: u32) -> usize {
        let [_, r, g, b] = colour.to_be_bytes();
        self.pixels
            .iter()
            .filter(|pixel| pixel[..3] == [r, g, b])
            .count()
    }

    /// Writes a PNG, to look at it.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        Ok(self.source.save_png(path)?)
    }
}

/// The program that has the keyboard. Not its title, which may say something of the user.
fn in_front() -> String {
    front_program().map_or_else(
        || "nobody knows".to_owned(),
        |(path, process)| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("{name}, process {process}")
        },
    )
}

/// Repeats `attempt` until it gives something or the time is over.
fn poll<T>(mut attempt: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(found) = attempt() {
            return Some(found);
        }
        if start.elapsed() > TIMEOUT {
            return None;
        }
        sleep(INTERVAL);
    }
}

/// The program to test: `LEVIEW_E2E_EXE` if it is set, otherwise a debug build of this source.
fn executable() -> anyhow::Result<PathBuf> {
    static EXECUTABLE: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    EXECUTABLE
        .get_or_init(|| {
            env::var_os("LEVIEW_E2E_EXE")
                .map_or_else(build, |path| Ok(PathBuf::from(path)))
                .map_err(|error| format!("{error:#}"))
        })
        .clone()
        .map_err(anyhow::Error::msg)
}

fn build() -> anyhow::Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO"))
        .args([
            "build",
            "--package",
            "leview",
            "--message-format",
            "json-render-diagnostics",
        ])
        .current_dir(root)
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !output.status.success() {
        bail!("leview does not build");
    }
    String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
        .next_back()
        .context("cargo did not say where leview.exe is")
}

fn new_folder() -> anyhow::Result<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let folder = env::temp_dir().join(format!("leview-e2e-{}-{count}", std::process::id()));
    fs::create_dir_all(&folder)?;
    Ok(folder)
}
