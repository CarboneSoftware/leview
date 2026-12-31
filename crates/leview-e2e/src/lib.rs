//! Drives the real `leview.exe` for the end-to-end tests, through UI Automation (decision 0014).
//!
//! The tests open real windows, so they run one at a time and with nobody using the computer:
//! `cargo test -p leview-e2e -- --test-threads=1`.

pub mod updates;

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, io};

use anyhow::{Context, anyhow, bail};
use leview_win::background;
use leview_win::process::{children, is_running};
use leview_win::sandbox::Trial;
use leview_win::startup::BACKGROUND_ARGUMENT;
use leview_win::window::{close, front_program, main_screen};
use serde_json::Value;
use uiautomation::core::UICondition;
use uiautomation::inputs::{Keyboard, Mouse, MouseButton};
use uiautomation::patterns::{
    UIInvokePattern, UITogglePattern, UITransformPattern, UIValuePattern, UIWindowPattern,
};
use uiautomation::screenshots::Screenshot;
use uiautomation::types::{ControlType, Point, Rect, TreeScope, UIProperty, WindowVisualState};
use uiautomation::variants::Variant;
use uiautomation::{UIAutomation, UIElement};

use crate::updates::{ADDRESS, InstalledTrial, KEY, UpdateServer};

/// Longest wait for something that has to happen.
const TIMEOUT: Duration = Duration::from_secs(20);
const INTERVAL: Duration = Duration::from_millis(50);
/// Longest wait for Windows to give the keyboard to a window.
const FOCUS: Duration = Duration::from_secs(1);
/// Longest wait for an update, which copies some hundred megabytes and may wait for the end of Leview first.
const INSTALLATION: Duration = Duration::from_secs(180);
/// The variable with the program to test, if it is not the one of this source.
const PROGRAM: &str = "LEVIEW_E2E_EXE";

/// Settings with which Leview makes no sound and does not offer to be the default application, which it does if it
/// is installed on this computer. It ends with its last window.
pub const SILENT: &str =
    r#"{"version":1,"background":false,"volume":0,"default_app_offer_done":true}"#;

/// The same, with Leview in the background: it goes on without windows. It is not that of the user, so Windows never starts
/// it.
pub const IN_BACKGROUND: &str =
    r#"{"version":1,"volume":0,"default_app_offer_done":true,"background":true}"#;

/// Where what is printed goes, in the folder of a test.
const PRINTED: &str = "printed";

/// A running Leview with a data folder of its own. Its process always ends with this value.
pub struct Leview {
    process: Child,
    /// The one that has the windows after an update, which the installer has started.
    next: Option<u32>,
    exe: PathBuf,
    /// Without one if it is an installed Leview.
    _trial: Option<Trial>,
    folder: PathBuf,
    automation: UIAutomation,
}

impl Leview {
    /// Starts Leview with these arguments and waits for its first window.
    pub fn start<A: AsRef<OsStr>>(args: &[A]) -> anyhow::Result<Self> {
        // The tests make no sound.
        Self::start_with_settings(args, SILENT)
    }

    /// The same with this `settings.json`, whose volume has to be 0 or very low.
    pub fn start_with_settings<A: AsRef<OsStr>>(
        args: &[A],
        settings: &str,
    ) -> anyhow::Result<Self> {
        Self::start_program(executable()?, args, settings, None)
    }

    /// As a computer without printers.
    pub fn start_without_printers<A: AsRef<OsStr>>(args: &[A]) -> anyhow::Result<Self> {
        require_trial_printers()?;
        Self::start_program(executable()?, args, SILENT, Some("none"))
    }

    /// With only [`TRIAL_PRINTER`], which asks the user where the file goes, as it always does.
    pub fn start_with_printer_that_asks<A: AsRef<OsStr>>(args: &[A]) -> anyhow::Result<Self> {
        require_trial_printers()?;
        Self::start_program(executable()?, args, SILENT, Some("ask"))
    }

    /// Starts the program that users have, for what is measured: the debug one draws much more slowly.
    pub fn start_optimised<A: AsRef<OsStr>>(args: &[A]) -> anyhow::Result<Self> {
        Self::start_program(optimised_executable()?, args, SILENT, None)
    }

    /// The trial of the updates that is installed, which asks this server for them.
    pub fn start_installed<A: AsRef<OsStr>>(
        installed: &InstalledTrial,
        args: &[A],
        server: &UpdateServer,
    ) -> anyhow::Result<Self> {
        Self::start_installed_with(installed, args, SILENT, server)
    }

    /// The same with this `settings.json`.
    pub fn start_installed_with<A: AsRef<OsStr>>(
        installed: &InstalledTrial,
        args: &[A],
        settings: &str,
        server: &UpdateServer,
    ) -> anyhow::Result<Self> {
        let server = [(ADDRESS, &*server.address), (KEY, &*server.key)];
        Self::launch(installed.program(), None, args, settings, None, &server)
    }

    /// The trial of the updates that is installed, as Windows starts Leview with the user.
    pub fn start_installed_hidden(installed: &InstalledTrial) -> anyhow::Result<Self> {
        let args = [BACKGROUND_ARGUMENT];
        Self::spawn(installed.program(), None, &args, IN_BACKGROUND, None, &[])
    }

    /// As Windows starts it with the user, with this `settings.json`. It waits for nothing, because there is no window.
    pub fn start_hidden(settings: &str) -> anyhow::Result<Self> {
        let (exe, trial) = Self::trial_of(executable()?)?;
        Self::spawn(exe, trial, &[BACKGROUND_ARGUMENT], settings, None, &[])
    }

    /// A debug build of this source that asks this server for the updates, without installing anything.
    pub fn start_for_updates<A: AsRef<OsStr>>(
        args: &[A],
        settings: &str,
        server: &UpdateServer,
    ) -> anyhow::Result<Self> {
        let trial = Trial::of(&build(&["--features", "e2e"])?)?;
        let exe = trial.program().to_owned();
        let server = [(ADDRESS, &*server.address), (KEY, &*server.key)];
        Self::launch(exe, Some(trial), args, settings, None, &server)
    }

    fn start_program<A: AsRef<OsStr>>(
        exe: PathBuf,
        args: &[A],
        settings: &str,
        printers: Option<&str>,
    ) -> anyhow::Result<Self> {
        let (exe, trial) = Self::trial_of(exe)?;
        Self::launch(exe, trial, args, settings, printers, &[])
    }

    /// The first image changes the permissions of the program, so it is another one that runs.
    fn trial_of(exe: PathBuf) -> anyhow::Result<(PathBuf, Option<Trial>)> {
        if env::var_os(PROGRAM).is_some() {
            return Ok((exe, None));
        }
        let trial = Trial::of(&exe)?;
        Ok((trial.program().to_owned(), Some(trial)))
    }

    fn launch<A: AsRef<OsStr>>(
        exe: PathBuf,
        trial: Option<Trial>,
        args: &[A],
        settings: &str,
        printers: Option<&str>,
        more: &[(&str, &str)],
    ) -> anyhow::Result<Self> {
        let leview = Self::spawn(exe, trial, args, settings, printers, more)?;
        // Windows may leave the window of a program started from a terminal behind the others.
        leview.window()?.set_focus()?;
        Ok(leview)
    }

    fn spawn<A: AsRef<OsStr>>(
        exe: PathBuf,
        trial: Option<Trial>,
        args: &[A],
        settings: &str,
        printers: Option<&str>,
        more: &[(&str, &str)],
    ) -> anyhow::Result<Self> {
        let folder = new_folder()?;
        fs::create_dir_all(folder.join("data"))?;
        fs::create_dir_all(folder.join(PRINTED))?;
        // Nothing of a test goes to a printer of the user. Only a debug build knows this.
        let printers = printers.map_or_else(|| folder.join(PRINTED), PathBuf::from);
        fs::write(folder.join("data/settings.json"), settings)?;
        let automation = UIAutomation::new()?;
        let process = Command::new(&exe)
            .args(args)
            .env("LEVIEW_DATA_DIR", folder.join("data"))
            .env("LEVIEW_TRACE", folder.join("trace.jsonl"))
            .env("LEVIEW_TRIAL_PRINTER", printers)
            .envs(more.iter().copied())
            .spawn()
            .with_context(|| format!("{} cannot start", exe.display()))?;
        Ok(Self {
            process,
            next: None,
            exe,
            _trial: trial,
            folder,
            automation,
        })
    }

    /// The first sheet that was printed, which is a PDF, once Windows has written it.
    pub fn printed(&self) -> anyhow::Result<PathBuf> {
        let path = self.folder.join(PRINTED).join("1.pdf");
        self.wait_for("what was printed", || {
            // Until Windows writes it, it is not opened.
            path.metadata().ok().filter(|file| file.len() > 0)?;
            let bytes = fs::read(&path).ok()?;
            bytes.starts_with(b"%PDF-").then_some(())
        })?;
        Ok(path)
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
        let mut later = Command::new(&self.exe)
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

    /// Closes the only window, waits for the end of the process and starts Leview again with the same data folder. What was
    /// recorded before is forgotten.
    pub fn restart<A: AsRef<OsStr>>(&mut self, args: &[A]) -> anyhow::Result<()> {
        self.close()?;
        self.wait_for_exit()?;
        self.reopen(args)
    }

    /// Starts Leview again with the same data folder, once its process has ended.
    pub fn reopen<A: AsRef<OsStr>>(&mut self, args: &[A]) -> anyhow::Result<()> {
        fs::remove_file(self.folder.join("trace.jsonl"))?;
        self.process = Command::new(&self.exe)
            .args(args)
            .env("LEVIEW_DATA_DIR", self.folder.join("data"))
            .env("LEVIEW_TRACE", self.folder.join("trace.jsonl"))
            .env("LEVIEW_TRIAL_PRINTER", self.folder.join(PRINTED))
            .spawn()?;
        self.window()?.set_focus()?;
        Ok(())
    }

    /// Where Leview keeps the positions of the long videos of this test.
    pub fn history_file(&self) -> PathBuf {
        self.folder.join("data/history.json")
    }

    /// The process that has the windows.
    pub fn process(&self) -> u32 {
        self.next.unwrap_or_else(|| self.process.id())
    }

    /// Waits until the installer has ended and has opened Leview again, which has the same data folder. From here on, this is
    /// that one.
    pub fn follow_update(&mut self) -> anyhow::Result<()> {
        self.follow_hidden_update()?;
        self.window()?;
        Ok(())
    }

    /// The same, if it had no windows to open again.
    pub fn follow_hidden_update(&mut self) -> anyhow::Result<()> {
        let before = self.process();
        let start = Instant::now();
        while start.elapsed() < INSTALLATION {
            let started = self.interfaces().unwrap_or_default();
            if let Some(next) = started.into_iter().rfind(|process| *process != before) {
                self.next = Some(next);
                if is_running(before) {
                    bail!("the Leview of before goes on");
                }
                return Ok(());
            }
            sleep(INTERVAL);
        }
        Err(self.missing("Leview after the update"))
    }

    /// Whether its process has not ended.
    pub fn is_running(&self) -> bool {
        is_running(self.process())
    }

    /// Asks it to leave the background, as the installer does.
    pub fn leave_background(&self) -> anyhow::Result<()> {
        let window = self.wait_for("the window that nobody sees", || {
            background::window_of(self.process())
        })?;
        close(window);
        Ok(())
    }

    /// Waits until an event with this name has been recorded so many times.
    pub fn wait_for_event(&self, name: &str, times: usize) -> anyhow::Result<()> {
        self.wait_for(name, || {
            (self.times_of(name).ok()?.len() >= times).then_some(())
        })
    }

    /// The processes with windows that have written their events here, in order.
    fn interfaces(&self) -> io::Result<Vec<u32>> {
        let trace = self.trace()?;
        let events = trace
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok());
        let starts =
            events.filter(|event| event["event"] == "process_start" && event["process"] == "ui");
        Ok(starts
            .filter_map(|event| event["pid"].as_u64()?.try_into().ok())
            .collect())
    }

    /// The process whose window the printer has opened to ask something, once it is in front.
    pub fn asking_printer(&self) -> anyhow::Result<u32> {
        self.wait_for("the window of the printer", || {
            let (_, process) = front_program()?;
            let workers = children(self.process()).ok()?;
            workers.contains(&process).then_some(process)
        })
    }

    /// What the windows of this Leview have in common. The small names that Windows shows over the buttons
    /// of a title bar belong to the process too, but they are not of the type `Window`.
    fn windows(&self) -> anyhow::Result<UICondition> {
        let process = self.automation.create_property_condition(
            UIProperty::ProcessId,
            Variant::from(i32::try_from(self.process())?),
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

    /// Presses a button that stays pressed, as a screen reader does.
    pub fn toggle(&self, id: &str) -> anyhow::Result<()> {
        Ok(self.find(id)?.get_pattern::<UITogglePattern>()?.toggle()?)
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

    /// Turns the wheel where the pointer is, which must be over this Leview: that many notches away from the
    /// user, or towards the user if it is negative.
    pub fn turn_wheel(&self, notches: i32) -> anyhow::Result<()> {
        self.require_ours(Mouse::get_cursor_pos()?, "what the wheel would turn")?;
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("wheel.ps1"))
            // PowerShell would take a negative number for the name of a parameter.
            .args([
                self.process().to_string(),
                notches.unsigned_abs().to_string(),
                if notches < 0 { "towards" } else { "away" }.to_owned(),
            ])
            .output()?;
        let said = String::from_utf8_lossy(&output.stdout);
        if said.trim() != "turned" {
            bail!(
                "the wheel did not turn: {said}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(())
    }

    /// Watches what is on screen in a control until [`Watch::stop`]. Another window in front would be in it.
    pub fn watch(&self, id: &str) -> anyhow::Result<Watch> {
        Watch::start(self.find(id)?.get_bounding_rectangle()?, true)
    }

    /// The same, but only its middle, to measure how soon it changes: looking at the whole of a large screen takes so
    /// long that it delays what is measured.
    pub fn watch_middle(&self, id: &str) -> anyhow::Result<Watch> {
        Watch::start(self.find(id)?.get_bounding_rectangle()?, false)
    }

    /// Watches how loud the sound is that the processes that this Leview has now give to Windows, until the end of
    /// what it returns. It needs a sound device, and a volume above 0, which can be very low.
    pub fn listen(&self) -> anyhow::Result<Listener> {
        let listener = Listener::start(&children(self.process())?)?;
        self.wait_for("the level of the sound", || {
            (!listener.levels().is_empty()).then_some(())
        })?;
        Ok(listener)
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
        if under != self.process() && !children(self.process())?.contains(&under) {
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

    /// The same without waits between the keys. It says when they were sent.
    pub fn press_at_once(&self, keys: &str) -> anyhow::Result<Instant> {
        self.focused()?;
        let sent = Instant::now();
        Keyboard::new().interval(0).send_keys(keys)?;
        Ok(sent)
    }

    /// Presses Shift with an arrow (`left`, `up`, `right` or `down`) so many times, or holds them down until the arrow has
    /// been said so many times. [`Self::press`] cannot: with Num Lock on, Windows lets go of Shift for its arrows.
    pub fn press_shift_arrow(&self, arrow: &str, times: u32, is_held: bool) -> anyhow::Result<()> {
        self.focused()?;
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("keys.ps1"))
            .args([&self.process().to_string(), arrow, &times.to_string()])
            .arg("-Shift")
            .args(is_held.then_some("-Held"))
            .output()?;
        let said = String::from_utf8_lossy(&output.stdout);
        if said.trim() != "pressed" {
            bail!(
                "the arrow was not pressed: {said}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(())
    }

    /// The control that has the keyboard, which must be of this Leview. For some milliseconds after a dialog of Windows closes,
    /// nothing has it.
    pub fn focused(&self) -> anyhow::Result<UIElement> {
        let start = Instant::now();
        loop {
            let focused = self.automation.get_focused_element();
            if let Ok(focused) = &focused
                && focused.get_process_id().ok() == Some(self.process())
            {
                return Ok(focused.clone());
            }
            if start.elapsed() > FOCUS {
                bail!(
                    "this Leview, process {}, does not have the keyboard. In front: {}",
                    self.process(),
                    in_front()
                );
            }
            sleep(Duration::from_millis(20));
        }
    }

    /// The Open dialog of Windows, which must be open or about to.
    pub fn open_dialog(&self) -> anyhow::Result<UIElement> {
        let class = self.automation.create_property_condition(
            UIProperty::ClassName,
            Variant::from("#32770"),
            None,
        )?;
        let window = self.window()?;
        self.wait_for("the Open dialog", || {
            window.find_first(TreeScope::Descendants, &class).ok()
        })
    }

    /// Chooses a file in the Open dialog of Windows, which must be open or about to.
    pub fn choose(&self, file: &Path) -> anyhow::Result<()> {
        self.choose_all(&[file])
    }

    /// The same with several files of a folder.
    pub fn choose_all(&self, files: &[&Path]) -> anyhow::Result<()> {
        let dialog = self.open_dialog()?;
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
        let names: Vec<_> = files
            .iter()
            .map(|file| file.to_str().context("the path is not Unicode"))
            .collect::<Result<_, _>>()?;
        // Several names have quotes around them.
        let names = match names[..] {
            [name] => name.to_owned(),
            _ => format!("\"{}\"", names.join("\" \"")),
        };
        part("1148", "Edit")?
            .get_pattern::<UIValuePattern>()?
            .set_value(&names)?;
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
        self.drag_files(files, on, true, held)
    }

    /// Drags files over this window as [`Self::drop_files`] does, but on the control there is another small window,
    /// where they are released. It takes no files, so they leave this Leview without being dropped.
    pub fn drag_files_past(
        &self,
        files: &[&Path],
        on: &str,
        held: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.drag_files(files, on, false, held)
    }

    fn drag_files(
        &self,
        files: &[&Path],
        on: &str,
        are_dropped: bool,
        held: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let target = self.uncovered_point(on)?;
        let bounds = self.window()?.get_bounding_rectangle()?;
        let (left, top) = (bounds.get_left() + 60, bounds.get_top() + 120);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("drag-source.ps1");
        let mut source = Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(script)
            .args(
                (!are_dropped)
                    .then(|| format!("-End:{},{}", target.get_x() - 30, target.get_y() - 30)),
            )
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
        let end = if are_dropped { "Copy" } else { "None" };
        if !said.contains(&format!("ended with {end}")) {
            bail!("the drag did not end with {end}\nUnder the pointer: {under}\nThe drag:\n{said}");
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

    /// Asks Windows for a window of this size, in design pixels, so that what fits in it does not depend on the
    /// scale of the screen. The window may not go below its minimum.
    pub fn resize(&self, width: f64, height: f64) -> anyhow::Result<()> {
        let scale = f64::from(main_screen().context("there is no screen")?.scale);
        Ok(self
            .window()?
            .get_pattern::<UITransformPattern>()?
            .resize(width * scale, height * scale)?)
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

    /// Minimises the window, or brings it back.
    pub fn minimise(&self, minimised: bool) -> anyhow::Result<()> {
        let state = if minimised {
            WindowVisualState::Minimized
        } else {
            WindowVisualState::Normal
        };
        let window = self.window()?.get_pattern::<UIWindowPattern>()?;
        Ok(window.set_window_visual_state(state)?)
    }

    /// The titles of all the windows, in alphabetical order.
    pub fn titles(&self) -> anyhow::Result<Vec<String>> {
        let desktop = self.automation.get_root_element()?;
        let windows = desktop.find_all(TreeScope::Children, &self.windows()?)?;
        let mut titles = windows
            .iter()
            .map(UIElement::get_name)
            .collect::<Result<Vec<_>, _>>()?;
        titles.sort();
        Ok(titles)
    }

    /// Asks the window to close, as Alt+F4 does.
    pub fn close(&self) -> anyhow::Result<()> {
        Ok(self.window()?.get_pattern::<UIWindowPattern>()?.close()?)
    }

    /// The folder of this test, with the data of Leview in `data`.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Waits until the process ends by itself. After an update, see [`Self::follow_update`], it is that of before.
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
            self.process(),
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

    /// When each of the events with this name was recorded, in microseconds.
    pub fn times_of(&self, name: &str) -> anyhow::Result<Vec<u64>> {
        Ok(self
            .trace()?
            .lines()
            // The last line may be half written.
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|event| event["event"] == name)
            .filter_map(|event| event["t_us"].as_u64())
            .collect())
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
        if let Some(next) = self.next.filter(|next| is_running(*next)) {
            // It is not a child of this process, so it is told by its number.
            if let Some(window) = background::window_of(next) {
                close(window);
            }
            if self.window_count().is_ok_and(|count| count > 0) {
                let _ = self.close();
            }
            if poll(|| (!is_running(next)).then_some(())).is_none() {
                let _ = Command::new("taskkill.exe")
                    .args(["/F", "/T", "/PID", &next.to_string()])
                    .output();
            }
        }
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

/// What a control had on screen at one moment.
pub struct Sample {
    /// Just before and just after looking at the screen.
    pub from: Instant,
    pub to: Instant,
    /// Where the pointer was just before.
    pub pointer: [i32; 2],
    /// The two pixels in the middle, one beside the other.
    pub middle: [[u8; 3]; 2],
}

/// How loud the sound was at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// Microseconds since 1970, as in the trace.
    pub t_us: u64,
    /// From 0 to 1. Nothing if no sound was playing, not even silence.
    pub peak: Option<f32>,
}

/// Looks again and again at the level of the sound, in the background.
pub struct Listener {
    source: Child,
    levels: Arc<Mutex<Vec<Level>>>,
}

impl Listener {
    fn start(processes: &[u32]) -> anyhow::Result<Self> {
        let processes: Vec<_> = processes.iter().map(u32::to_string).collect();
        let mut source = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("sound-levels.ps1"))
            .arg(processes.join(","))
            .stdout(Stdio::piped())
            .spawn()?;
        let output = source.stdout.take().context("it says nothing")?;
        let levels = Arc::new(Mutex::new(Vec::new()));
        let heard = levels.clone();
        spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let Some((time, peak)) = line.split_once(' ') else {
                    continue;
                };
                // Anything else is why it cannot go on, and then nothing is heard.
                let Ok(t_us) = time.parse() else {
                    eprintln!("{line}");
                    continue;
                };
                let peak = peak.parse().ok();
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(Level { t_us, peak });
            }
        });
        Ok(Self { source, levels })
    }

    /// What it has seen until now, in order.
    pub fn levels(&self) -> Vec<Level> {
        self.levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What it has seen from a moment, in microseconds since 1970, until another.
    pub fn between(&self, from: u64, until: u64) -> Vec<Level> {
        let mut levels = self.levels();
        levels.retain(|level| (from..until).contains(&level.t_us));
        levels
    }

    /// The levels of the time that comes now.
    pub fn during(&self, time: Duration) -> Vec<Level> {
        let from = now_us();
        sleep(time);
        self.between(from, now_us())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.source.kill();
        let _ = self.source.wait();
    }
}

/// Microseconds since 1970, as in the trace.
pub fn now_us() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| {
        u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
    })
}

/// How much of a control had one of the colours that it has behind the image, from 0 to 1.
pub struct Coverage {
    pub at: Instant,
    pub blank: f64,
}

/// Looks at a control again and again, in the background.
pub struct Watch {
    stop: Arc<AtomicBool>,
    samples: JoinHandle<anyhow::Result<Vec<Sample>>>,
    coverages: JoinHandle<anyhow::Result<Vec<Coverage>>>,
}

impl Watch {
    /// One pixel in this many, on each side, is enough to know whether a part is blank.
    const STEP: usize = 8;
    /// The stage in light, in dark and in full screen.
    const BEHIND: [[u8; 3]; 3] = [[0xE3; 3], [0x10; 3], [0; 3]];

    fn start(bounds: Rect, whole: bool) -> anyhow::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let middle = [
            i32::midpoint(bounds.get_left(), bounds.get_right()),
            i32::midpoint(bounds.get_top(), bounds.get_bottom()),
        ];
        let is_over = stop.clone();
        let samples = spawn(move || {
            let mut samples = Vec::new();
            while !is_over.load(Ordering::Relaxed) {
                let pointer = Mouse::get_cursor_pos()?;
                let from = Instant::now();
                let seen = Screenshot::capture_rect(Rect::new(
                    middle[0],
                    middle[1],
                    middle[0] + 2,
                    middle[1] + 1,
                ))?;
                samples.push(Sample {
                    from,
                    to: Instant::now(),
                    pointer: [pointer.get_x(), pointer.get_y()],
                    middle: [colour(seen.pixels(), 0), colour(seen.pixels(), 1)],
                });
                sleep(Duration::from_millis(2));
            }
            Ok(samples)
        });
        let is_over = stop.clone();
        let coverages = spawn(move || {
            let mut coverages = Vec::new();
            while whole && !is_over.load(Ordering::Relaxed) {
                let at = Instant::now();
                let seen = Screenshot::capture_rect(bounds)?;
                let width = seen.width() as usize;
                let looked = (0..seen.height() as usize)
                    .step_by(Self::STEP)
                    .flat_map(|y| (0..width).step_by(Self::STEP).map(move |x| y * width + x));
                let [mut blank, mut all] = [0_u32; 2];
                for pixel in looked {
                    all += 1;
                    blank += u32::from(Self::BEHIND.contains(&colour(seen.pixels(), pixel)));
                }
                coverages.push(Coverage {
                    at,
                    blank: f64::from(blank) / f64::from(all),
                });
                sleep(Duration::from_millis(5));
            }
            Ok(coverages)
        });
        Ok(Self {
            stop,
            samples,
            coverages,
        })
    }

    /// What it has seen, in order.
    pub fn stop(self) -> anyhow::Result<(Vec<Sample>, Vec<Coverage>)> {
        self.stop.store(true, Ordering::Relaxed);
        let failed = |_| anyhow!("the screen could not be watched");
        Ok((
            self.samples.join().map_err(failed)??,
            self.coverages.join().map_err(failed)??,
        ))
    }
}

/// Red, green and blue of a pixel, from blue, green, red and alpha.
fn colour(pixels: &[u8], index: usize) -> [u8; 3] {
    let start = index * 4;
    match pixels.get(start..start + 3) {
        Some(&[b, g, r]) => [r, g, b],
        _ => [0; 3],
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
    // Not always the same, so that it does not go at the pace of an animation and always see the same frames.
    for more in (0..50).step_by(17).cycle() {
        if let Some(found) = attempt() {
            return Some(found);
        }
        if start.elapsed() > TIMEOUT {
            break;
        }
        sleep(INTERVAL + Duration::from_millis(more));
    }
    None
}

/// The only printer that a test may use. What goes to it ends in a file.
pub const TRIAL_PRINTER: &str = "Microsoft Print to PDF";

/// Fails if the program to test may not be a debug build of this source, the only one that leaves the printers of the user
/// alone. Every test that opens the Print dialog calls it first.
pub fn require_trial_printers() -> anyhow::Result<()> {
    if env::var_os(PROGRAM).is_some() {
        bail!("{PROGRAM} is set, and that program could print with a printer of the user");
    }
    Ok(())
}

/// The program to test: `LEVIEW_E2E_EXE` if it is set, otherwise a debug build of this source.
fn executable() -> anyhow::Result<PathBuf> {
    static EXECUTABLE: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    EXECUTABLE
        .get_or_init(|| {
            env::var_os(PROGRAM)
                .map_or_else(|| build(&[]), |path| Ok(PathBuf::from(path)))
                .map_err(|error| format!("{error:#}"))
        })
        .clone()
        .map_err(anyhow::Error::msg)
}

/// `LEVIEW_E2E_EXE` if it is set, otherwise a release build of this source.
fn optimised_executable() -> anyhow::Result<PathBuf> {
    static EXECUTABLE: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    EXECUTABLE
        .get_or_init(|| {
            env::var_os(PROGRAM)
                .map_or_else(|| build(&["--release"]), |path| Ok(PathBuf::from(path)))
                .map_err(|error| format!("{error:#}"))
        })
        .clone()
        .map_err(anyhow::Error::msg)
}

fn build(profile: &[&str]) -> anyhow::Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO"))
        .args([
            "build",
            "--package",
            "leview",
            "--message-format",
            "json-render-diagnostics",
        ])
        .args(profile)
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
